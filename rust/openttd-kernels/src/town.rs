/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Town state ownership, growth simulation, authority checks, and ratings (`src/town_cmd.cpp`,
//! `src/town.h`, and delivery hooks from `src/economy.cpp`).
//!
//! Per-town `State` (referenced via `TownRef::state`) owns `name`, `text`, `SimulationFields`
//! (`valid_history`, `xy`, `num_houses`, `population`, `radius`, `goal`, `ratings`, `received`,
//! `noise_reached`, `time_until_rebuild`, `statues`, `have_ratings`, `unwanted`, `exclusivity`,
//! `exclusive_counter`, `larger_town`, `layout`, and town name fields), `supplied: Vec<Supplied>`,
//! `id_counts: Vec<u16>`, `class_counts: Vec<u16>`, `GrowthFields`, and
//! `stations_near: crate::station::StationList`. Process-wide `GameState` statics hold
//! `GENERATING_TOWN`, `BUILDING_COUNTS` (`GlobalCounts`), `HOUSE_CANDIDATES` (fixed
//! `NUM_HOUSES`-slot `MaybeUninit` scratch), and `RATING_TEST` (nested depth plus `BTreeMap`).
//!
//! Core types and entry points cover `TownFlag`/`TownFlags`, `TownCouncilAttitudes`,
//! `TownRatingCheckType`, `TownAction`/`TownActions`, `Slots`, `SuppliedEntry`,
//! `AuthorityServices`, `Leaves`, `RoadChoice`, `CommandResult`, `BuildTownHouse`, `Engine<'_>`,
//! `ResolvingTown<'_>`, `RatedTown`, `RatingChange`, authority checks
//! (`check_if_authority_allows_new_station`, `check_for_town_rating`), rating test mode and
//! mutations (`set_town_rating_test_mode`, `change_town_rating`), simulation loops (`tick_all`,
//! `economy_towns_monthly`), town road-type and population/transported queries, and
//! `extern "C"` exports (`openttd_rust_town_*` and `openttd_test_town_stations`).
//!
//! Submodules:
//! - `commands`: town commands, authority actions, and ordered deletion.
//! - `founding`: town founding, placement, and map generation.
//! - `house`: house lifecycle, tile loop, clearing, terraforming, cargo, placement, and caches.
//! - `import`: `LoadTownData` ordered validation and partial import.
//! - `names`: town name validation and retry policy.
//! - `policy`: remaining town policies such as `update_town_max_pass`.
//! - `resolver`: town and house `NewGRF` scope/resolver objects, house class IDs, and
//!   `HouseAnimationBase`.
//! - `spatial`: simulation town kd-tree index (`GameState<Kdtree<TownID>>`).
//!
//! Town shells and pool, canonical tile map storage, shared caches, and language/file/JSON I/O
//! remain native behind `Leaves` and `AuthorityServices`. Every entry is serialized by the
//! game-state mutex; `State` pointers stay live for the shell lifetime, `Slots` views end before
//! any vector resize, `OnceCell` caches inside `Engine<'_>`/`ResolvingTown<'_>` are entry-local,
//! and commands and `NewGRF` callbacks run directly only after all private-state borrows end.
#![allow(
    unsafe_code,
    missing_docs,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::many_single_char_names,
    clippy::collapsible_if,
    clippy::collapsible_match,
    clippy::decimal_bitwise_operands
)]
pub mod commands;
pub mod founding;
pub mod house;
pub mod import;
pub mod names;
pub(crate) mod policy;
pub mod resolver;
pub(crate) mod spatial;

use crate::base_station_base;
use crate::bitmath_func::{gb, has_bit, set_bit};
use crate::bridge::MAX_BRIDGES;
use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::cargotype::TownAcceptanceEffect;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_type::{CompanyID, CompanyMask, MAX_COMPANIES, Owner};
use crate::direction_func::{
    change_diag_dir, diag_dir_to_axis, is_valid_diag_direction, reverse_diag_dir,
};
use crate::direction_type::{DiagDirDiff, DiagDirection, Direction};
use crate::history_type::{HISTORY_RECORDS, LAST_MONTH};
use crate::house::{
    BuildingFlag, BuildingFlags, HOUSE_NO_CLASS, HouseExtraFlag, HouseSpec, HouseZone, HouseZones,
    INVALID_HOUSE_ID, NUM_HOUSE_ZONES, NUM_HOUSES, TOWN_HOUSE_COMPLETED,
};
use crate::house_type::{HouseClassID, HouseID};
use crate::landscape_type::LandscapeType;
use crate::map_func::Map;
use crate::map_type::TileIndexDiffC;
use crate::math::{clamp_to_u8, clamp_to_u16, clamp_to_u32, round_div_su};
use crate::newgrf_callbacks::HouseCallbackMask;
use crate::random_func::chance16;
use crate::road::RoadTypeFlag;
use crate::road_func::diag_dir_to_road_bits;
use crate::road_type::{DisallowedRoadDirections, RoadBits, RoadTramType, RoadType};
use crate::services::Services;
use crate::services_assert::native_assert;
use crate::slope_func::{
    complement_slope, inclined_slope, is_slope_with_one_corner_raised, is_steep_slope,
};
use crate::slope_type::Slope;
use crate::tile_type::{TileIndex, TileType, TropicZone};
use crate::timer_game_tick::TOWN_GROWTH_TICKS;
use crate::town_type::{
    RATING_GROWTH_MAXIMUM, RATING_GROWTH_UP_STEP, RATING_MAXIMUM, RATING_MINIMUM,
    RATING_ROAD_NEEDED_HOSTILE, RATING_ROAD_NEEDED_LENIENT, RATING_ROAD_NEEDED_NEUTRAL,
    RATING_ROAD_NEEDED_PERMISSIVE, RATING_STATION_DOWN_STEP, RATING_STATION_UP_STEP,
    RATING_TUNNEL_BRIDGE_NEEDED_HOSTILE, RATING_TUNNEL_BRIDGE_NEEDED_LENIENT,
    RATING_TUNNEL_BRIDGE_NEEDED_NEUTRAL, RATING_TUNNEL_BRIDGE_NEEDED_PERMISSIVE, RATING_VERYPOOR,
    TownExpandMode, TownExpandModes, TownID, TownLayout,
};
use crate::transport_type::TransportType;
use crate::window_func::invalidate_window_data;
use crate::window_type::{WindowClass, WindowNumber};

/// `NUM_TAE`, as the length of the per-effect town arrays.
const NUM_TAE: usize = TownAcceptanceEffect::NUM_TAE.to_underlying() as usize;

/// Value for custom town number in difficulty settings (`town.h`).
pub const CUSTOM_TOWN_NUMBER_DIFFICULTY: u32 = 4;

/// The town only needs this cargo in the winter (any amount).
pub const TOWN_GROWTH_WINTER: u32 = 0xFFFF_FFFE;
/// The town needs the cargo for growth when on desert (any amount).
pub const TOWN_GROWTH_DESERT: u32 = 0xFFFF_FFFF;
/// Special value for `Town::growth_rate` to disable town growth.
pub const TOWN_GROWTH_RATE_NONE: u16 = 0xFFFF;
/// Max amount of original town ticks that still fit into `uint16_t`, about equal to
/// `UINT16_MAX / TOWN_GROWTH_TICKS` but slightly less to simplify calculations.
pub const MAX_TOWN_GROWTH_TICKS: u16 = 930;

/// Town flags (`town.h`), as bit positions, retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TownFlag(u8);
#[allow(
    non_upper_case_globals,
    reason = "original town.h TownFlag enumerators"
)]
impl TownFlag {
    /// Conditions for town growth are met. Grow according to `Town::growth_rate`.
    pub const IsGrowing: Self = Self(0);
    /// There can be only one church by town.
    pub const HasChurch: Self = Self(1);
    /// There can be only one stadium by town.
    pub const HasStadium: Self = Self(2);
    /// Growth rate is controlled by GS.
    pub const CustomGrowth: Self = Self(3);
}
/// Set of `TownFlag`s (`town.h`), retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TownFlags(u8);
crate::strong_typedef_type::impl_base!(TownFlags, u8);
crate::base_bitset_type::impl_enum_bitset!(
    TownFlags, TownFlag, u8;
    EMPTY, from_element, test, reset_mut, set_mut, any;
    bitset_ops
);

/// Settings for town council attitudes (`town.h`), retaining every underlying byte.
/// Rating tables index by the attitude's value; the lenient, tolerant and hostile
/// values join with their first named Rust user.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TownCouncilAttitudes(u8);
crate::enum_type::impl_underlying!(TownCouncilAttitudes, u8; from_underlying);
impl TownCouncilAttitudes {
    /// Permissive (local authority disabled).
    pub const TOWN_COUNCIL_PERMISSIVE: Self = Self(3);
}

/// Action types that a company must ask permission for to a town authority (`town.h`).
/// Native callers pass the element; Rust indexes the needed-rating table by it.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TownRatingCheckType(u8);
#[allow(
    non_upper_case_globals,
    reason = "original town.h TownRatingCheckType enumerators"
)]
impl TownRatingCheckType {
    /// Removal of a road owned by the town.
    pub const RoadRemove: Self = Self(0);
    /// Removal of a tunnel or bridge owned by the town.
    pub const TunnelBridgeRemove: Self = Self(1);
    /// End marker.
    pub const End: Self = Self(2);
}

/// Town actions of a company (`town.h`), retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TownAction(u8);
crate::enum_type::impl_underlying!(TownAction, u8);
crate::enum_type::impl_increment!(TownAction, u8; range);
#[allow(
    non_upper_case_globals,
    reason = "original town.h TownAction enumerators"
)]
impl TownAction {
    /// Small advertising campaign.
    pub const AdvertiseSmall: Self = Self(0);
    /// Medium advertising campaign.
    pub const AdvertiseMedium: Self = Self(1);
    /// Large advertising campaign.
    pub const AdvertiseLarge: Self = Self(2);
    /// Rebuild the roads.
    pub const RoadRebuild: Self = Self(3);
    /// Build a statue.
    pub const BuildStatue: Self = Self(4);
    /// Fund new buildings.
    pub const FundBuildings: Self = Self(5);
    /// Buy exclusive transport rights.
    pub const BuyRights: Self = Self(6);
    /// Try to bribe the council.
    pub const Bribe: Self = Self(7);
    /// End marker.
    pub const End: Self = Self(8);
}

/// Native `TownActions`, retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TownActions(u8);
crate::strong_typedef_type::impl_base!(TownActions, u8; base);
crate::base_bitset_type::impl_enum_bitset!(TownActions, TownAction, u8; EMPTY, set_mut, test);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct TownRef {
    pub shell: *mut crate::town_type::TownHandle,
    pub state: *mut State,
    pub id: TownID,
}
use crate::game_state::GameState;
use crate::raw_field::{read_field, write_field};
use crate::table::strings::STR_ERROR_LOCAL_AUTHORITY_REFUSES_TO_ALLOW_THIS;
use std::{cell::OnceCell, ffi::c_void};

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Received {
    pub old_max: u16,
    pub new_max: u16,
    pub old_act: u16,
    pub new_act: u16,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SimulationFields {
    pub valid_history: u64,
    pub xy: u32,
    pub num_houses: u32,
    pub population: u32,
    pub radius: [u32; NUM_HOUSE_ZONES as usize],
    pub goal: [u32; NUM_TAE],
    pub ratings: [i16; MAX_COMPANIES as usize],
    pub received: [Received; NUM_TAE],
    pub noise_reached: u16,
    pub time_until_rebuild: u16,
    pub statues: u16,
    pub have_ratings: u16,
    pub unwanted: [u8; MAX_COMPANIES as usize],
    pub exclusivity: u8,
    pub exclusive_counter: u8,
    pub larger_town: bool,
    pub layout: u8,
    pub townnamegrfid: u32,
    pub townnametype: u16,
    pub townnameparts: u32,
}
impl Default for SimulationFields {
    fn default() -> Self {
        Self {
            valid_history: 0,
            xy: TileIndex::INVALID_TILE.base(),
            num_houses: 0,
            population: 0,
            radius: [0; NUM_HOUSE_ZONES as usize],
            goal: [0; NUM_TAE],
            ratings: [0; MAX_COMPANIES as usize],
            received: [Received::default(); NUM_TAE],
            noise_reached: 0,
            time_until_rebuild: 0,
            statues: 0,
            have_ratings: 0,
            unwanted: [0; MAX_COMPANIES as usize],
            exclusivity: CompanyID::Invalid.base(),
            exclusive_counter: 0,
            larger_town: false,
            layout: 0,
            townnamegrfid: 0,
            townnametype: 0,
            townnameparts: 0,
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SuppliedHistory {
    pub production: u32,
    pub transported: u32,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Supplied {
    pub cargo: u8,
    pub history: [SuppliedHistory; HISTORY_RECORDS],
}
impl Default for Supplied {
    fn default() -> Self {
        Self {
            cargo: CargoType::INVALID_CARGO.base(),
            history: [SuppliedHistory::default(); HISTORY_RECORDS],
        }
    }
}
#[repr(C)]
pub struct Slots {
    pub data: *mut c_void,
    pub size: usize,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GrowthFields {
    pub counter: u16,
    pub rate: u16,
    pub funding: u8,
    pub road: u8,
    pub flags: u8,
}
#[derive(Default)]
pub struct State {
    name: Vec<u8>,
    text: Vec<u8>,
    pub(crate) simulation: SimulationFields,
    supplied: Vec<Supplied>,
    id_counts: Vec<u16>,
    class_counts: Vec<u16>,
    growth: GrowthFields,
    stations_near: crate::station::StationList,
}
/// `t->received[effect].new_act += amount` (`economy.cpp`'s `DeliverGoods`).
///
/// # Safety
/// Live serialized town owner and original cargo acceptance effect.
pub(crate) unsafe fn add_received(owner: *mut State, effect: TownAcceptanceEffect, amount: u32) {
    unsafe {
        let count = &mut (*owner).simulation.received[usize::from(effect.to_underlying())].new_act;
        *count = count.wrapping_add(amount as u16);
    }
}
/// The town's nearby station set, for immediate borrows only.
pub(crate) fn stations_near(state: *mut State) -> *mut crate::station::StationList {
    // SAFETY: Live owner supplied by the caller's resolved town.
    unsafe { &raw mut (*state).stations_near }
}
/// Native `Town::stations_near` facade storage.
/// # Safety
/// `state` is live; the alias ends with the owner.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_stations_near(
    state: *mut State,
) -> *mut crate::station::StationList {
    stations_near(state)
}
/// `Town::GetCargoSupplied` followed by the original history-period lookup.
///
/// # Safety
/// Live serialized canonical owner; the returned value is a copy.
unsafe fn supplied_history(
    state: *const State,
    cargo: CargoType,
    period: u8,
) -> Option<SuppliedHistory> {
    if !is_valid_cargo_type(cargo) {
        return None;
    }
    let index = unsafe { find_supplied(state, cargo) };
    unsafe {
        let rows = &(*state).supplied;
        rows.get(index).map(|s| s.history[usize::from(period)])
    }
}
/// Read only the canonical `Town::xy` at the original observation point.
///
/// # Safety
/// The caller supplies a live owner; this immediate copied read retains no borrow.
pub(crate) unsafe fn position(state: *const State) -> TileIndex {
    // SAFETY: Caller establishes owner lifetime and serialized access.
    TileIndex::from_base(unsafe { (*state).simulation.xy })
}
/// The members and pool operations `MakeDefaultName` uses of its `T`, a live pool item.
pub(crate) trait DefaultName: Copy + PartialEq {
    /// `T::GetPoolSize()`.
    fn pool_size() -> usize;
    /// `T::GetIfValid(index)`.
    fn get_if_valid(index: usize) -> Option<Self>;
    /// `xy`.
    fn xy(self) -> TileIndex;
    /// `town`.
    fn town(self) -> *mut crate::town_type::TownHandle;
    /// `town = value`.
    fn set_town(self, town: *mut crate::town_type::TownHandle);
    /// `town_cn`.
    fn town_cn(self) -> u16;
    /// `town_cn = value`.
    fn set_town_cn(self, town_cn: u16);
    /// `name.empty()`.
    fn is_name_empty(self) -> bool;
    /// `IsOfType(obj)`.
    fn is_of_type(self, world: &crate::map_func::World<'_>, obj: Self) -> bool;
}

/// `MakeDefaultName`: set the default name for a depot/waypoint. `obj` is the object/instance
/// we want to find the name for.
pub(crate) fn make_default_name<T: DefaultName>(world: &crate::map_func::World<'_>, obj: T) {
    /* We only want to set names if it hasn't been set before, or when we're calling from afterload. */
    native_assert!(obj.is_name_empty() || obj.town_cn() == u16::MAX);

    obj.set_town(spatial::closest_town_from_tile_in(world, obj.xy(), u32::MAX).cast_mut());

    /* Find first unused number belonging to this town. This can never fail,
     * as long as there can be at most 65535 waypoints/depots in total.
     *
     * This does 'n * m' search, but with 32bit 'used' bitmap, it needs at
     * most 'n * (1 + ceil(m / 32))' steps (n - number of waypoints in pool,
     * m - number of waypoints near this town).
     * Usually, it needs only 'n' steps.
     *
     * If it wasn't using 'used' and 'idx', it would just search for increasing 'next',
     * but this way it is faster */

    let mut used: u32 = 0; // bitmap of used waypoint numbers, sliding window with 'next' as base
    let mut next: u32 = 0; // first number in the bitmap
    let mut idx = 0; // index where we will stop
    let mut cid = 0; // current index, goes to T::GetPoolSize()-1, then wraps to 0

    loop {
        /* check only valid waypoints... */
        if let Some(lobj) = T::get_if_valid(cid)
            && obj != lobj
        {
            /* only objects within the same city and with the same type */
            if lobj.town() == obj.town() && lobj.is_of_type(world, obj) {
                /* if lobj->town_cn < next, uint will overflow to '+inf' */
                let i = u32::from(lobj.town_cn()).wrapping_sub(next);

                if i < 32 {
                    set_bit(&mut used, i as u8); // update bitmap
                    if i == 0 {
                        /* shift bitmap while the lowest bit is '1';
                         * increase the base of the bitmap too */
                        loop {
                            used >>= 1;
                            next += 1;
                            if !has_bit(used, 0) {
                                break;
                            }
                        }
                        /* when we are at 'idx' again at end of the loop and
                         * 'next' hasn't changed, then no object had town_cn == next,
                         * so we can safely use it */
                        idx = cid;
                    }
                }
            }
        }

        cid += 1;
        if cid == T::pool_size() {
            cid = 0; // wrap to zero...
        }
        if cid == idx {
            break;
        }
    }

    obj.set_town_cn(next as u16); // set index...
}
/// Read only `Town::cache.squared_town_zone_radius[zone]` at the original observation point.
///
/// # Safety
/// The caller supplies a live owner; this immediate copied read retains no borrow.
pub(crate) unsafe fn squared_town_zone_radius(state: *const State, zone: HouseZone) -> u32 {
    // SAFETY: Caller establishes owner lifetime and serialized access.
    unsafe { (*state).simulation.radius[usize::from(zone.to_underlying())] }
}
/// Read only the canonical population at the original observation point.
///
/// # Safety
/// The caller supplies a live owner; this immediate copied read retains no borrow.
pub(crate) unsafe fn population(state: *const State) -> u32 {
    // SAFETY: Caller establishes owner lifetime and serialized access.
    unsafe { (*state).simulation.population }
}
/// Read only the canonical house count at the original observation point.
///
/// # Safety
/// The caller supplies a live owner; this immediate copied read retains no borrow.
pub(crate) unsafe fn num_houses(state: *const State) -> u32 {
    // SAFETY: Caller establishes owner lifetime and serialized access.
    unsafe { (*state).simulation.num_houses }
}
/// `GetTownRadiusGroup` over live canonical town fields. No owner borrow crosses
/// a callback. The caller supplies the original live town and valid tile.
pub(crate) unsafe fn get_town_radius_group(
    state: *const State,
    tile: TileIndex,
    map: crate::map_func::Map,
) -> HouseZone {
    let state = unsafe { &*state };
    let dist = map.distance_square(tile, TileIndex::from_base(state.simulation.xy));
    if state.growth.funding != 0 && dist <= 25 {
        return HouseZone::TownCentre;
    }
    let mut smallest = HouseZone::TownEdge;
    for i in HouseZones::HZ_ZONE_ALL.iter() {
        if dist < state.simulation.radius[usize::from(i.to_underlying())] {
            smallest = i;
        }
    }
    smallest
}
/// `Town::road_build_months`: fund road reconstruction in action?
/// # Safety
/// Caller supplies a live, serialized owner.
pub(crate) unsafe fn road_build_months(state: *const State) -> u8 {
    // SAFETY: one field-sized read of the caller's live owner.
    unsafe { (*state).growth.road }
}
static GENERATING_TOWN: GameState<bool> = GameState::new(false);
/// Store `_generating_town` and return its previous value.
pub(crate) fn generating_exchange(generating: bool) -> bool {
    // SAFETY: Serialized game-state entry; the flag is process-wide.
    unsafe { std::ptr::replace(GENERATING_TOWN.get(), generating) }
}
/// `TownTicksToGameTicks`: convert original town tick counters, including tick
/// zero, to game ticks.
fn town_ticks_to_game_ticks(ticks: u16) -> u16 {
    ((i32::from(ticks.min(MAX_TOWN_GROWTH_TICKS)) + 1) * TOWN_GROWTH_TICKS - 1) as u16
}

/// `UpdateTownRadius`: update the cached town zone radii of a town, based on the
/// number of houses.
unsafe fn update_town_radius(state: *mut State) {
    const TOWN_SQUARED_TOWN_ZONE_RADIUS_DATA: [[u32; NUM_HOUSE_ZONES as usize]; 23] = [
        [4, 0, 0, 0, 0], // 0
        [16, 0, 0, 0, 0],
        [25, 0, 0, 0, 0],
        [36, 0, 0, 0, 0],
        [49, 0, 4, 0, 0],
        [64, 0, 4, 0, 0], // 20
        [64, 0, 9, 0, 1],
        [64, 0, 9, 0, 4],
        [64, 0, 16, 0, 4],
        [81, 0, 16, 0, 4],
        [81, 0, 16, 0, 4], // 40
        [81, 0, 25, 0, 9],
        [81, 36, 25, 0, 9],
        [81, 36, 25, 16, 9],
        [81, 49, 0, 25, 9],
        [81, 64, 0, 25, 9], // 60
        [81, 64, 0, 36, 9],
        [81, 64, 0, 36, 16],
        [100, 81, 0, 49, 16],
        [100, 81, 0, 49, 25],
        [121, 81, 0, 49, 25], // 80
        [121, 81, 0, 49, 25],
        [121, 81, 0, 49, 36], // 88
    ];
    // SAFETY: Immediate field accesses on live owner; this helper invokes no services.
    let num_houses = unsafe { (*state).simulation.num_houses };
    let radius = if (num_houses as usize) < TOWN_SQUARED_TOWN_ZONE_RADIUS_DATA.len() * 4 {
        TOWN_SQUARED_TOWN_ZONE_RADIUS_DATA[(num_houses / 4) as usize]
    } else {
        let mass = (num_houses / 8) as i32;
        /* Actually we are proportional to sqrt() but that's right because we are covering an area.
         * The offsets are to make sure the radii do not decrease in size when going from the table
         * to the calculated value.*/
        let mut radius = [0; NUM_HOUSE_ZONES as usize];
        radius[usize::from(HouseZone::TownEdge.to_underlying())] =
            mass.wrapping_mul(15).wrapping_sub(40) as u32;
        radius[usize::from(HouseZone::TownOutskirt.to_underlying())] =
            mass.wrapping_mul(9).wrapping_sub(15) as u32;
        radius[usize::from(HouseZone::TownOuterSuburb.to_underlying())] = 0;
        radius[usize::from(HouseZone::TownInnerSuburb.to_underlying())] =
            mass.wrapping_mul(5).wrapping_sub(5) as u32;
        radius[usize::from(HouseZone::TownCentre.to_underlying())] =
            mass.wrapping_mul(3).wrapping_add(5) as u32;
        radius
    };
    // SAFETY: No callback or competing native access during this owner mutation.
    unsafe {
        (*state).simulation.radius = radius;
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_update_radius(state: *mut State) {
    // SAFETY: Native shell supplies its live single owner.
    unsafe {
        update_town_radius(state);
    }
}
/// Special values for town list window for the data parameter of `InvalidateWindowData`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TownDirectoryInvalidateWindowData(i32);
crate::enum_type::impl_underlying!(TownDirectoryInvalidateWindowData, i32; to_underlying);
impl TownDirectoryInvalidateWindowData {
    /// The population of a town changed.
    pub const TDIWD_POPULATION_CHANGE: Self = Self(1);
    /// The town directory is resorted.
    pub const TDIWD_FORCE_RESORT: Self = Self(2);
}
/// `ChangePopulation`: change the town's population as recorded in the town cache, town
/// label, and town directory.
///
/// `shell` supplies the town's native shell, which only the label update reads.
unsafe fn change_population(
    leaves: &Leaves,
    state: *mut State,
    shell: impl FnOnce() -> *mut crate::town_type::TownHandle,
    t: TownID,
    amount: i32,
) {
    // SAFETY: Field mutation ends before the presentation service can reenter.
    unsafe {
        (*state).simulation.population = population(state).wrapping_add(amount as u32);
    }
    // SAFETY: Immediate serialized read ends before presentation callbacks.
    if unsafe { *GENERATING_TOWN.get() } {
        return;
    }
    // Cargo requirements may appear/vanish for small populations.
    invalidate_window_data(WindowClass::WC_TOWN_VIEW, WindowNumber::from(t), 0, false);
    // SAFETY: Canonical client setting; the immediate load ends before the service.
    if unsafe { leaves.shared().settings().population_in_label.read() } {
        (leaves.update_virt)(shell());
    }
    invalidate_window_data(
        WindowClass::WC_TOWN_DIRECTORY,
        WindowNumber::from_base(0),
        TownDirectoryInvalidateWindowData::TDIWD_POPULATION_CHANGE.0,
        false,
    );
}
/// `Town::Iterate()`: the valid towns in pool order from `TownID::Begin`. `next(from)`
/// is the pool's next valid index at or after `from`, or `u32::MAX` past the end; it is
/// called only when the iteration advances, after the previous town's visit.
pub(crate) fn iterate(mut next: impl FnMut(u32) -> u32) -> impl Iterator<Item = TownID> {
    let mut from = Some(u32::from(TownID::Begin.base()));
    std::iter::from_fn(move || {
        let id = next(from?);
        if id == u32::MAX {
            from = None;
            return None;
        }
        from = Some(id.wrapping_add(1));
        Some(TownID::from_base(id as u16))
    })
}
/// `Town::Iterate()` over a lookup that resolves each town, ending at a null shell.
pub(crate) fn iterate_refs(mut next: impl FnMut(u32) -> TownRef) -> impl Iterator<Item = TownRef> {
    let mut from = Some(u32::from(TownID::Begin.base()));
    std::iter::from_fn(move || {
        let town = next(from?);
        if town.shell.is_null() {
            from = None;
            return None;
        }
        from = Some(u32::from(town.id.base()).wrapping_add(1));
        Some(town)
    })
}
/// `GetWorldPopulation`: the total population of the world.
pub(crate) fn get_world_population(leaves: &Leaves) -> u32 {
    let mut total = 0_u32;
    for town in iterate(|from| leaves.next_town(from)) {
        // SAFETY: The leaves' immutable shared table.
        let owner = (unsafe { &*leaves.shared }.town_owner_by_id)(u32::from(town.base()));
        // SAFETY: Iterator supplied a live shell; copy read ends before next callback.
        total = total.wrapping_add(unsafe { population(owner) });
    }
    total
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_world_population(leaves: *const Leaves) -> u32 {
    // SAFETY: Immutable table remains live; no owner access spans pool iteration.
    get_world_population(unsafe { &*leaves })
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_town_new() -> *mut State {
    Box::into_raw(Box::default())
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_destroy(state: *mut State) {
    // SAFETY: The shell owns this allocation, destroying it exactly once.
    unsafe {
        drop(Box::from_raw(state));
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_growth(state: *mut State) -> *mut GrowthFields {
    // SAFETY: Stable owner allocation; native trivial aliases live until destruction.
    unsafe { &raw mut (*state).growth }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_simulation(state: *mut State) -> *mut SimulationFields {
    simulation(state)
}
/// The town's simulation fields, for field-sized accesses at their observation points.
pub(crate) fn simulation(state: *mut State) -> *mut SimulationFields {
    // SAFETY: Stable shell-owned allocation. C++ starts the matching trivial native
    // object's lifetime here; aliases remain valid until owner destruction.
    unsafe { &raw mut (*state).simulation }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_supplied_view(state: *mut State) -> Slots {
    // SAFETY: Serialized shell-owned vector. Views end before reserve/insert.
    let supplied = unsafe { &mut (*state).supplied };
    Slots {
        data: supplied.as_mut_ptr().cast(),
        size: supplied.len(),
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_supplied_reserve(state: *mut State, capacity: usize) {
    // SAFETY: No native vector views survive mutation, matching std::vector.
    let supplied = unsafe { &mut (*state).supplied };
    if capacity > supplied.len() {
        supplied.reserve(capacity - supplied.len());
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_supplied_insert(
    state: *mut State,
    at: usize,
    cargo: u8,
) -> *mut Supplied {
    // SAFETY: Native facade supplies the source's valid insertion position.
    let supplied = unsafe { &mut (*state).supplied };
    supplied.insert(
        at,
        Supplied {
            cargo,
            ..Supplied::default()
        },
    );
    supplied.as_mut_ptr().wrapping_add(at)
}
/// Copied insertion result: native starts a matching trivial lifetime only for
/// a newly allocated row, preserving histories when the cargo already exists.
#[repr(C)]
pub struct SuppliedEntry {
    pub entry: *mut Supplied,
    pub created: bool,
}
/// `Town::GetOrCreateCargoSupplied`.
pub(crate) unsafe fn supplied_entry(state: *mut State, cargo: CargoType) -> SuppliedEntry {
    // SAFETY: Live sole owner, no native vector views survive its mutation.
    let rows = unsafe { &mut (*state).supplied };
    let at = rows.partition_point(|row| row.cargo < cargo.base());
    let created = at == rows.len() || rows[at].cargo != cargo.base();
    if created {
        rows.insert(
            at,
            Supplied {
                cargo: cargo.base(),
                ..Supplied::default()
            },
        );
    }
    SuppliedEntry {
        entry: rows.as_mut_ptr().wrapping_add(at),
        created,
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_supplied_entry(
    state: *mut State,
    cargo: u8,
) -> SuppliedEntry {
    // SAFETY: Native facade has ended every vector view before this call.
    unsafe { supplied_entry(state, CargoType::from_base(cargo)) }
}
/// `Town::GetCargoSupplied`'s lookup: the index of the cargo's supplied row, or the
/// row count when the town supplies none of it.
///
/// # Safety
/// Live serialized owner; no callback or mutation during the read.
pub(crate) unsafe fn find_supplied(state: *const State, cargo: CargoType) -> usize {
    // SAFETY: Immediate shared owner access, with no callbacks or mutation.
    let rows = unsafe { &(*state).supplied };
    let at = rows.partition_point(|row| row.cargo < cargo.base());
    if at == rows.len() || rows[at].cargo != cargo.base() {
        rows.len()
    } else {
        at
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_supplied_find(state: *const State, cargo: u8) -> usize {
    unsafe { find_supplied(state, CargoType::from_base(cargo)) }
}
impl SuppliedHistory {
    /// `Town::SuppliedHistory::PercentTransported`.
    pub(crate) fn percent_transported(self) -> u8 {
        if self.production == 0 {
            return 0;
        }
        // Original uint32 multiplication wraps before division and uint8 clamping.
        clamp_to_u8(i64::from(
            self.transported.wrapping_mul(256) / self.production,
        ))
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_percent_transported(
    history: *const SuppliedHistory,
) -> u8 {
    // SAFETY: Native supplies one matching live history; the copy ends the reads.
    unsafe { *history }.percent_transported()
}
#[derive(Default)]
struct GlobalCounts {
    ids: Vec<u32>,
    classes: Vec<u32>,
}
static BUILDING_COUNTS: GameState<GlobalCounts> = GameState::new(GlobalCounts {
    ids: Vec::new(),
    classes: Vec::new(),
});
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_id_counts(state: *mut State) -> Slots {
    // SAFETY: Canonical serialized vector. Native views end before resize.
    let counts = unsafe { &mut (*state).id_counts };
    Slots {
        data: counts.as_mut_ptr().cast(),
        size: counts.len(),
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_class_counts(state: *mut State) -> Slots {
    // SAFETY: Canonical serialized vector. Native views end before resize.
    let counts = unsafe { &mut (*state).class_counts };
    Slots {
        data: counts.as_mut_ptr().cast(),
        size: counts.len(),
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_town_global_id_counts() -> Slots {
    // SAFETY: Game-state-mutex serialized access; no service call or reentry.
    let counts = unsafe { &mut (*BUILDING_COUNTS.get()).ids };
    Slots {
        data: counts.as_mut_ptr().cast(),
        size: counts.len(),
    }
}
/// `IncreaseBuildingCount`: count one built house part in its town and the
/// process-wide totals.
unsafe fn increase_building(state: *mut State, house: HouseID, class: HouseClassID) {
    // SAFETY: Original valid spec/count indices; no callback while borrowed.
    let state = unsafe { &mut *state };
    // SAFETY: All counters are serialized by the game-state mutex.
    let global = unsafe { &mut *BUILDING_COUNTS.get() };
    state.id_counts[usize::from(house)] = state.id_counts[usize::from(house)].wrapping_add(1);
    global.ids[usize::from(house)] = global.ids[usize::from(house)].wrapping_add(1);
    if class != HOUSE_NO_CLASS {
        state.class_counts[usize::from(class)] =
            state.class_counts[usize::from(class)].wrapping_add(1);
        global.classes[usize::from(class)] = global.classes[usize::from(class)].wrapping_add(1);
    }
}
/// `DecreaseBuildingCount`: saturating removal of one house part from town and
/// process-wide totals.
unsafe fn decrease_building(state: *mut State, house: HouseID, class: HouseClassID) {
    // SAFETY: Source valid indices and serialized original lifetime preconditions.
    let state = unsafe { &mut *state };
    // SAFETY: No callback spans the process-wide global count access.
    let global = unsafe { &mut *BUILDING_COUNTS.get() };
    state.id_counts[usize::from(house)] = state.id_counts[usize::from(house)].saturating_sub(1);
    global.ids[usize::from(house)] = global.ids[usize::from(house)].saturating_sub(1);
    if class != HOUSE_NO_CLASS {
        state.class_counts[usize::from(class)] =
            state.class_counts[usize::from(class)].saturating_sub(1);
        global.classes[usize::from(class)] = global.classes[usize::from(class)].saturating_sub(1);
    }
}
/// `TryBuildTownHouse`'s static probability vector of `(HouseID, probability)`.
struct HouseCandidates {
    slots: [std::mem::MaybeUninit<(HouseID, u32)>; NUM_HOUSES as usize],
    len: usize,
}
static HOUSE_CANDIDATES: GameState<HouseCandidates> = GameState::new(HouseCandidates {
    slots: [std::mem::MaybeUninit::uninit(); NUM_HOUSES as usize],
    len: 0,
});
fn clear_house_candidates() {
    unsafe {
        (*HOUSE_CANDIDATES.get()).len = 0;
    }
}
fn add_house_candidate(house: HouseID, weight: u32) {
    // SAFETY: HouseSpec's original maximum is NUM_HOUSES=4096. No callback occurs.
    let candidates = unsafe { &mut *HOUSE_CANDIDATES.get() };
    candidates.slots[candidates.len].write((house, weight));
    candidates.len += 1;
}
fn take_house_candidate(mut random: u32) -> (HouseID, u32) {
    // SAFETY: Source's positive total guarantees an initialized weighted slot.
    // The source's static probability vector is also replaced by reentrant builds.
    let candidates = unsafe { &mut *HOUSE_CANDIDATES.get() };
    let index = (0..candidates.len)
        .find(|&at| {
            // SAFETY: Every slot below len was written while collecting specs.
            let (_, weight) = unsafe { candidates.slots[at].assume_init() };
            if weight > random {
                true
            } else {
                random -= weight;
                false
            }
        })
        .expect("random draw is below total candidate weight");
    // SAFETY: Selected and final slots are occupied. Match source swap/pop order.
    let selected = unsafe { candidates.slots[index].assume_init() };
    candidates.len -= 1;
    candidates.slots[index] = candidates.slots[candidates.len];
    selected
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RoadChoice {
    pub introduction_date: crate::timer_game_calendar::CalendarDate,
    pub max_speed: u16,
    pub town_build: bool,
}
/// Narrow authority settings are read only at their source short-circuit points.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AuthorityServices {
    pub town_index: extern "C" fn(*const crate::town_type::TownHandle) -> u16,
}
impl AuthorityServices {
    /// `t->index` of the live town `town`.
    pub(crate) fn index(&self, town: *const crate::town_type::TownHandle) -> TownID {
        TownID::from_base((self.town_index)(town))
    }
}

/// `_settings_game.difficulty.town_council_tolerance`, from the settings catalog.
pub(crate) fn council_tolerance(s: &Services) -> u8 {
    // SAFETY: The catalog addresses the process-wide setting; one field-sized load.
    unsafe { s.settings().town_council_tolerance.read() }
}
/// `_settings_game.economy.dist_local_authority`, from the settings catalog.
pub(crate) fn authority_distance(s: &Services) -> u8 {
    // SAFETY: The catalog addresses the process-wide setting; one field-sized load.
    unsafe { s.settings().dist_local_authority.read() }
}

/// `CheckIfAuthorityAllowsNewStation`: checks whether the local authority allows
/// construction of a new station (rail, road, airport, dock) on the given tile.
/// No Rust owner borrow crosses a service; errors retain full native parameters.
/// # Safety
/// `result` is live native result storage for the call.
pub(crate) unsafe fn check_if_authority_allows_new_station(
    a: &AuthorityServices,
    s: &Services,
    c: &crate::services::CommandCostServices,
    result: *mut crate::services::CommandCost,
    tile: TileIndex,
    flags: DoCommandFlags,
) {
    /* The required rating is hardcoded to RATING_VERYPOOR (see below), not the authority attitude setting, so we can bail out like this. */
    if TownCouncilAttitudes(council_tolerance(s)) == TownCouncilAttitudes::TOWN_COUNCIL_PERMISSIVE {
        (c.zero)(result);
        return;
    }
    let company = (s.current_company)();
    if !crate::company_base::is_valid_id(s, crate::company_type::CompanyID::from_base(company))
        || flags.test(DoCommandFlag::NoTestTownRating)
    {
        (c.zero)(result);
        return;
    }
    let town = spatial::closest_town_from_tile(s, tile, u32::from(authority_distance(s)));
    if town.is_null() {
        (c.zero)(result);
        return;
    }
    let owner = (s.town_owner)(town);
    // SAFETY: Live single owner and valid company; immediate copy ends here.
    let rating = unsafe { (*owner).simulation.ratings[usize::from(company)] };
    if i32::from(rating) > RATING_VERYPOOR {
        (c.zero)(result);
    } else {
        (c.error_param)(
            result,
            STR_ERROR_LOCAL_AUTHORITY_REFUSES_TO_ALLOW_THIS.base(),
            u64::from(a.index(town).base()),
        );
    }
}
/// The command flags of a positional export's `NoTestTownRating` boolean.
fn no_test_flags(no_test: bool) -> DoCommandFlags {
    if no_test {
        DoCommandFlags::from_element(DoCommandFlag::NoTestTownRating)
    } else {
        DoCommandFlags::from_base(0)
    }
}
/// Native stack result and immutable tables remain live through this invocation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_authority_station(
    authority: *const AuthorityServices,
    services: *const Services,
    costs: *const crate::services::CommandCostServices,
    result: *mut crate::services::CommandCost,
    tile: u32,
    no_test: bool,
) {
    // SAFETY: Native immutable tables live for this synchronous invocation.
    unsafe {
        check_if_authority_allows_new_station(
            &*authority,
            &*services,
            &*costs,
            result,
            TileIndex::from_base(tile),
            no_test_flags(no_test),
        );
    }
}

/// `CheckforTownRating`: does the town authority allow the (destructive) action of the
/// current company? A null town always allows it.
/// # Safety
/// `town` is null or a live shell; `result` is live native result storage.
pub(crate) unsafe fn check_for_town_rating(
    a: &AuthorityServices,
    s: &Services,
    c: &crate::services::CommandCostServices,
    result: *mut crate::services::CommandCost,
    flags: DoCommandFlags,
    town: *const crate::town_type::TownHandle,
    kind: TownRatingCheckType,
) {
    let owner = OnceCell::new();
    // SAFETY: As this function's contract.
    unsafe {
        check_for_town_rating_resolving(
            a,
            s,
            c,
            result,
            flags,
            ResolvingTown {
                town,
                owner: &owner,
            },
            kind,
        );
    }
}
/// A town shell and its owner, resolved at the owner's first access in the entry. The cell
/// starts empty in each entry and only ever holds the owner of `town`, which stays live for
/// the entry; it stores the raw pointer and keeps no borrow of the town's state.
#[derive(Clone, Copy)]
pub(crate) struct ResolvingTown<'a> {
    pub town: *const crate::town_type::TownHandle,
    pub owner: &'a OnceCell<*mut State>,
}
/// [`check_for_town_rating`], resolving the town's owner into `t.owner` at its first access,
/// for a caller that resolves the town once per entry and uses it again afterwards.
/// # Safety
/// As [`check_for_town_rating`].
pub(crate) unsafe fn check_for_town_rating_resolving(
    a: &AuthorityServices,
    s: &Services,
    c: &crate::services::CommandCostServices,
    result: *mut crate::services::CommandCost,
    flags: DoCommandFlags,
    t: ResolvingTown<'_>,
    kind: TownRatingCheckType,
) {
    /* minimum rating needed to be allowed to remove stuff */
    const NEEDED_RATING: [[i32; TownRatingCheckType::End.0 as usize]; 4] = [
        /* RoadRemove, TunnelBridgeRemove */
        [
            RATING_ROAD_NEEDED_LENIENT,
            RATING_TUNNEL_BRIDGE_NEEDED_LENIENT,
        ], // Lenient
        [
            RATING_ROAD_NEEDED_NEUTRAL,
            RATING_TUNNEL_BRIDGE_NEEDED_NEUTRAL,
        ], // Neutral
        [
            RATING_ROAD_NEEDED_HOSTILE,
            RATING_TUNNEL_BRIDGE_NEEDED_HOSTILE,
        ], // Hostile
        [
            RATING_ROAD_NEEDED_PERMISSIVE,
            RATING_TUNNEL_BRIDGE_NEEDED_PERMISSIVE,
        ], // Permissive
    ];
    let ResolvingTown { town, owner } = t;
    /* if magic_bulldozer cheat is active, town doesn't restrict your destructive actions */
    if town.is_null() {
        (c.zero)(result);
        return;
    }
    let company = (s.current_company)();
    if !crate::company_base::is_valid_id(s, crate::company_type::CompanyID::from_base(company))
        || crate::cheat::magic_bulldozer()
        || flags.test(DoCommandFlag::NoTestTownRating)
    {
        (c.zero)(result);
        return;
    }
    /* check if you're allowed to remove the road/bridge/tunnel
     * owned by a town no removal if rating is lower than ... depends now on
     * difficulty setting. Minimum town rating selected by difficulty level
     */
    let needed = NEEDED_RATING[usize::from(council_tolerance(s))][usize::from(kind.0)];
    let owner = *owner.get_or_init(|| (s.town_owner)(town));
    // SAFETY: Live owner, valid company; scratch/native rating access ends here.
    let rating = unsafe { get_rating(owner, town, CompanyID::from_base(company)) };
    if rating < needed {
        (c.error_param)(
            result,
            STR_ERROR_LOCAL_AUTHORITY_REFUSES_TO_ALLOW_THIS.base(),
            u64::from(a.index(town).base()),
        );
    } else {
        (c.zero)(result);
    }
}
/// Original destructive-action rating check, including scratch-rating precedence.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_authority_remove(
    authority: *const AuthorityServices,
    services: *const Services,
    costs: *const crate::services::CommandCostServices,
    result: *mut crate::services::CommandCost,
    town: *const crate::town_type::TownHandle,
    no_test: bool,
    kind: u8,
) {
    // SAFETY: Native immutable tables and stack-owned result outlive this call.
    unsafe {
        check_for_town_rating(
            &*authority,
            &*services,
            &*costs,
            result,
            no_test_flags(no_test),
            town,
            TownRatingCheckType(kind),
        );
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Leaves {
    pub shared: *const Services,
    pub map_log_x: extern "C" fn() -> u32,
    pub environment: crate::services::EnvironmentServices,
    pub climate: extern "C" fn() -> u8,
    pub road_info: extern "C" fn(u8) -> RoadChoice,
    pub dirty_authority: extern "C" fn(u32),
    pub dirty_town: extern "C" fn(u32),
    pub terraform_price: extern "C" fn() -> i64,
    pub set_road_town: extern "C" fn(u32, u32),
    pub exchange_company: extern "C" fn(u32) -> u32,
    pub make_house: extern "C" fn(u32, u32, u32, u32),

    /// `Town::UpdateVirtCoord`: resize the sign (label) of the town after it changes.
    pub update_virt: extern "C" fn(*mut crate::town_type::TownHandle),
    pub build_bridge: extern "C" fn(u32, u32, u32, u32, u32) -> bool,
    pub build_tunnel: extern "C" fn(u32, u32, u32) -> bool,
    pub houses: *const house::HouseServices,
}
impl Leaves {
    pub(crate) fn shared(&self) -> &Services {
        // SAFETY: Every town table points at its live immutable shared services.
        unsafe { &*self.shared }
    }
    pub(crate) fn next_town(&self, from: u32) -> u32 {
        (self.shared().town_next_id)(from)
    }
}
pub type StationActivity = crate::station_service::StationActivity;
#[derive(Clone, Copy)]
pub struct CommandResult {
    pub cost: i64,
    pub success: bool,
}
/// The possible states of town growth (`town_cmd.cpp`), over its `int` underlying type.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct TownGrowthResult(i32);
#[allow(
    non_upper_case_globals,
    reason = "original town_cmd.cpp TownGrowthResult enumerators"
)]
impl TownGrowthResult {
    const Succeed: Self = Self(0);
    const SearchStopped: Self = Self(1);
    const Continue: Self = Self(2);
}
/// `BuildTownHouse`'s arguments after the town, in the original's order: the tile, the spec
/// `hs` of the house `house`, its random bits and whether it is built completed and protected.
#[derive(Clone, Copy)]
pub(crate) struct BuildTownHouse {
    pub(crate) tile: TileIndex,
    pub(crate) hs: *const HouseSpec,
    pub(crate) house: HouseID,
    pub(crate) random_bits: u8,
    pub(crate) house_completed: bool,
    pub(crate) is_protected: bool,
}
/// The construction state `MakeTownHouse` writes into every part of a house.
#[derive(Clone, Copy)]
struct HouseConstruction {
    /// The counter of the construction stage.
    counter: u8,
    /// The current construction stage.
    stage: u8,
    /// Random bits for newgrf houses to use.
    random_bits: u8,
    /// Whether the house is protected from the town upgrading it.
    is_protected: bool,
}
/// `Command<CMD_BUILD_ROAD>::Do(flags, tile, rcmd, rt, DRD_NONE, town).Succeeded()` over the
/// entry's road command context: [`build_road`] in the game, a recording mock in the growth
/// fixtures.
type BuildRoad = fn(
    *const crate::road_cmd::CommandContext,
    DoCommandFlags,
    TileIndex,
    RoadBits,
    RoadType,
    TownID,
) -> bool;
/// The game's [`BuildRoad`]: the road command over the entry's live native stack context.
fn build_road(
    road: *const crate::road_cmd::CommandContext,
    flags: DoCommandFlags,
    tile: TileIndex,
    rcmd: RoadBits,
    rt: RoadType,
    town: TownID,
) -> bool {
    // SAFETY: growth entries supply a live outer native stack context.
    unsafe {
        let road = &*road;
        road.do_build(
            flags,
            tile,
            rcmd,
            rt,
            crate::road_type::DisallowedRoadDirections::DRD_NONE,
            town,
        );
        road.succeeded()
    }
}
/// `owner` is the town's live state for the entry; field accesses end before services.
#[derive(Clone)]
struct Engine<'a> {
    road: *const crate::road_cmd::CommandContext,
    build_road: BuildRoad,
    leaves: &'a Leaves,
    services: &'a Services,
    map: OnceCell<Map>,
    owner: *mut State,
    house_shell: OnceCell<*mut crate::town_type::TownHandle>,
}
/// Map geometry and tile accessors in the original vocabulary. Each delegates to
/// the shared map arithmetic or one native tile service.
impl Engine<'_> {
    /// `_settings_game.economy.town_growth_rate`, from the settings catalog.
    fn growth_rate_setting(&self) -> u8 {
        // SAFETY: The catalog addresses the process-wide setting; one field-sized load.
        unsafe { self.services.settings().town_growth_rate.read() }
    }
    /// `_settings_game.economy.allow_town_level_crossings`, from the settings catalog.
    fn allow_town_level_crossings(&self) -> bool {
        // SAFETY: The catalog addresses the process-wide setting; one field-sized load.
        unsafe { self.services.settings().allow_town_level_crossings.read() }
    }
    fn map(&self) -> Map {
        *self.map.get_or_init(|| {
            let mut map = self.services.map();
            map.log_x = (self.leaves.map_log_x)();
            map
        })
    }
    fn is_valid_tile(&self, tile: TileIndex) -> bool {
        (self.services.tile_valid)(tile.base())
    }
    fn get_tile_slope(&self, tile: TileIndex) -> Slope {
        Slope::from_underlying((self.services.tile_slope)(tile.base()))
    }
    fn get_tile_z(&self, tile: TileIndex) -> i32 {
        (self.services.tile_z)(tile.base())
    }
    fn get_tile_max_z(&self, tile: TileIndex) -> i32 {
        (self.services.tile_max_z)(tile.base())
    }
    /// Return the `RoadBits` of a tile, ignoring depot and bay road stops (`GetTownRoadBits`).
    fn get_town_road_bits(&self, tile: TileIndex) -> RoadBits {
        let world = crate::map_func::World::new(self.services);
        if world.is_road_depot_tile(tile) || world.is_bay_road_stop_tile(tile) {
            return RoadBits::ROAD_NONE;
        }

        crate::road_map::get_any_road_bits(self.services, tile, RoadTramType::RTT_ROAD, true)
    }
    /// `RandomDiagDir`.
    fn random_diag_dir(&self) -> DiagDirection {
        DiagDirection::from_underlying(
            self.services
                .random_range(u32::from(DiagDirection::DIAGDIR_END.to_underlying()))
                as u8,
        )
    }
}
/// The bound town's fields, each read or written at its original observation point.
impl Engine<'_> {
    /// The town's native shell, resolved at its first use in the entry; the entry
    /// already resolved its owner.
    fn town_shell(&self, t: TownID) -> *mut crate::town_type::TownHandle {
        *self
            .house_shell
            .get_or_init(|| (self.services.town_by_id)(u32::from(t.base())))
    }
    fn bind(mut self, town: TownID) -> Self {
        self.owner = (self.services.town_owner_by_id)(u32::from(town.base()));
        self
    }
    /// `Town::xy`.
    fn xy(&self) -> TileIndex {
        // SAFETY: Stable live owner; each immediate field read ends before services.
        unsafe { position(self.owner) }
    }
    /// `Town::cache.num_houses`.
    fn num_houses(&self) -> u32 {
        // SAFETY: Stable live owner; each immediate field read ends before services.
        unsafe { num_houses(self.owner) }
    }
    fn set_num_houses(&self, value: u32) {
        write_field!(self.owner, simulation.num_houses, value);
    }
    /// `Town::cache.population`.
    fn population(&self) -> u32 {
        // SAFETY: Stable live owner; each immediate field read ends before services.
        unsafe { population(self.owner) }
    }
    fn layout(&self) -> TownLayout {
        TownLayout::from_underlying(read_field!(self.owner, simulation.layout))
    }
    fn larger_town(&self) -> bool {
        read_field!(self.owner, simulation.larger_town)
    }
    fn goal(&self) -> [u32; NUM_TAE] {
        read_field!(self.owner, simulation.goal)
    }
    /// `Town::received[i].old_act`.
    fn received_old_act(&self, i: usize) -> u32 {
        // SAFETY: Source bounds and immediate owner access before any callback.
        unsafe { u32::from((*self.owner).simulation.received[i].old_act) }
    }
    fn grow_counter(&self) -> u16 {
        // SAFETY: Entry resolves its live owner once; immediate access ends here.
        unsafe { (*self.owner).growth.counter }
    }
    fn set_grow_counter(&self, value: u16) {
        // SAFETY: No owner reference spans a callback or possible reentry.
        unsafe {
            (*self.owner).growth.counter = value;
        }
    }
    fn growth_rate(&self) -> u16 {
        // SAFETY: Entry resolves its live owner once; immediate access ends here.
        unsafe { (*self.owner).growth.rate }
    }
    fn set_growth_rate(&self, value: u16) {
        // SAFETY: No owner reference spans a callback or possible reentry.
        unsafe {
            (*self.owner).growth.rate = value;
        }
    }
    fn fund_buildings_months(&self) -> u8 {
        // SAFETY: Entry resolves its live owner once; immediate access ends here.
        unsafe { (*self.owner).growth.funding }
    }
    fn set_fund_buildings_months(&self, value: u8) {
        // SAFETY: No owner reference spans a callback or possible reentry.
        unsafe {
            (*self.owner).growth.funding = value;
        }
    }
    fn flags(&self) -> TownFlags {
        // SAFETY: Entry resolves its live owner once; immediate access ends here.
        TownFlags(unsafe { (*self.owner).growth.flags })
    }
    fn set_flags(&self, value: TownFlags) {
        // SAFETY: No owner reference spans a callback or possible reentry.
        unsafe {
            (*self.owner).growth.flags = value.0;
        }
    }
    /// `t->flags.Set(flag)`.
    fn flags_set(&self, flag: TownFlag) {
        let mut flags = self.flags();
        flags.set(flag);
        self.set_flags(flags);
    }
    /// `t->flags.Reset(flag)`.
    fn flags_reset(&self, flag: TownFlag) {
        let mut flags = self.flags();
        flags.reset(flag);
        self.set_flags(flags);
    }
}
/// Commands the growth engine issues; each completes before the next owner access.
impl Engine<'_> {
    /// `Command<CMD_BUILD_ROAD>::Do(flags, tile, rcmd, rt, DRD_NONE, town).Succeeded()`.
    fn cmd_build_road(
        &self,
        flags: DoCommandFlags,
        tile: TileIndex,
        rcmd: RoadBits,
        rt: RoadType,
        town: TownID,
    ) -> bool {
        (self.build_road)(self.road, flags, tile, rcmd, rt, town)
    }
    /// `CMD_LANDSCAPE_CLEAR` or, with its slope and direction, `CMD_TERRAFORM_LAND`.
    fn landscape_command(
        &self,
        flags: DoCommandFlags,
        tile: TileIndex,
        terraform: Option<(Slope, bool)>,
    ) -> CommandResult {
        let commands = unsafe { &*(*self.leaves.houses).commands };
        let table = unsafe { &*(commands.landscape_commands)() };
        let costs = unsafe { &*table.costs };
        unsafe {
            /* SAFETY: synchronous costs never escape or outlive this call. */
            crate::command::with_cost(costs, |out| {
                if let Some((edges, dir)) = terraform {
                    crate::landscape_cmd::terraform_command(
                        commands, out.0, tile, edges, dir, flags,
                    );
                } else {
                    crate::landscape_cmd::clear_command(commands, out.0, tile, flags);
                }
                CommandResult {
                    cost: out.get_cost(),
                    success: out.succeeded(),
                }
            })
        }
    }
    /// `Command<CMD_LANDSCAPE_CLEAR>::Do(flags, tile)`.
    fn cmd_landscape_clear(&self, flags: DoCommandFlags, tile: TileIndex) -> CommandResult {
        self.landscape_command(flags, tile, None)
    }
    /// `Command<CMD_TERRAFORM_LAND>::Do(flags, tile, edges, dir)`.
    fn cmd_terraform_land(
        &self,
        flags: DoCommandFlags,
        tile: TileIndex,
        edges: Slope,
        dir: bool,
    ) -> CommandResult {
        self.landscape_command(flags, tile, Some((edges, dir)))
    }
}
/// `{DoCommandFlag::Auto, DoCommandFlag::NoWater}`.
const DC_AUTO_NO_WATER: DoCommandFlags = DoCommandFlags::from_element(DoCommandFlag::Auto)
    .with(DoCommandFlags::from_element(DoCommandFlag::NoWater));
/// `{DoCommandFlag::Execute, DoCommandFlag::Auto, DoCommandFlag::NoWater}`.
const DC_EXECUTE_AUTO_NO_WATER: DoCommandFlags =
    DoCommandFlags::from_element(DoCommandFlag::Execute)
        .with(DoCommandFlags::from_element(DoCommandFlag::Auto))
        .with(DoCommandFlags::from_element(DoCommandFlag::NoWater));
/// `{DoCommandFlag::Execute, DoCommandFlag::Auto}`.
const DC_EXECUTE_AUTO: DoCommandFlags = DoCommandFlags::from_element(DoCommandFlag::Execute)
    .with(DoCommandFlags::from_element(DoCommandFlag::Auto));
/// Growth rates, station ratings and growth state (`town_cmd.cpp`).
impl Engine<'_> {
    /// `ForAllStationsNearTown`: `func` receives the station catchment table with
    /// each station within the town edge zone.
    fn for_all_stations_near_town(
        &self,
        mut func: impl FnMut(&crate::station::CatchmentServices, *mut crate::station::BaseStation),
    ) {
        let xy = self.xy();
        // SAFETY: The bound town's live owner, as `Engine` holds it for the entry.
        let radius = unsafe { squared_town_zone_radius(self.owner, HouseZone::TownEdge) };
        /* Ideally the search radius should be close to the actual town zone 0 radius.
         * The true radius is not stored or calculated anywhere, only the squared radius. */
        /* The efficiency of this search might be improved for large towns and many stations on the map,
         * by using an integer square root approximation giving a value not less than the true square root. */
        let search_radius = radius / 2;
        let c = unsafe { &*(self.services.station_catchment)() };
        crate::station::spatial::for_all_stations_radius(self.services, xy, search_radius, |st| {
            if self.map().distance_square(base_station_base::xy(st), xy) <= radius {
                func(c, st);
            }
        });
    }
    /// `CountActiveStations`: the amount of active stations in the range of the
    /// town (`HZB_TOWN_EDGE`).
    fn count_active_stations(&self) -> u32 {
        let mut n = 0_u32;
        self.for_all_stations_near_town(|c, st| {
            let activity = unsafe { crate::station_service::activity((c.owner)(st)) };
            if activity.time_since_load <= 20 || activity.time_since_unload <= 20 {
                n = n.wrapping_add(1);
            }
        });
        n
    }
    /// `UpdateTownGrowCounter`: update the grow counter after a growth rate change.
    /// Preserves relative house building progress whenever it can.
    fn update_town_grow_counter(&self, prev_growth_rate: u16) {
        if self.growth_rate() == TOWN_GROWTH_RATE_NONE {
            return;
        }
        if prev_growth_rate == TOWN_GROWTH_RATE_NONE {
            self.set_grow_counter(self.growth_rate().min(self.grow_counter()));
            return;
        }
        let numerator = u32::from(self.grow_counter()) * (u32::from(self.growth_rate()) + 1);
        self.set_grow_counter(
            round_div_su(numerator as i32, u32::from(prev_growth_rate) + 1) as u16,
        );
    }
    /// `GetNormalGrowthRate`: the growth rate in normal conditions (custom growth
    /// rate not set). If town growth speed is set to None(0) returns the same rate
    /// as if it was Normal(2).
    fn get_normal_growth_rate(&self) -> u16 {
        /*
         * Note:
         * Unserviced+unfunded towns get an additional malus in UpdateTownGrowth(),
         * so the "320" is actually not better than the "420".
         */
        const GROW_COUNT_VALUES: [[u32; 6]; 2] = [
            [120, 120, 120, 100, 80, 60],   // Fund new buildings has been activated
            [320, 420, 300, 220, 160, 100], // Normal values
        ];
        let n = self.count_active_stations();
        let mut m =
            GROW_COUNT_VALUES[usize::from(self.fund_buildings_months() == 0)][n.min(5) as usize];
        let growth_multiplier = if u32::from(self.growth_rate_setting()) == 0 {
            1
        } else {
            u32::from(self.growth_rate_setting()) - 1
        };
        m >>= growth_multiplier;
        if self.larger_town() {
            m /= 2;
        }
        town_ticks_to_game_ticks((m / (self.num_houses() / 50 + 1)) as u16)
    }
    /// `UpdateTownGrowthRate`.
    fn update_town_growth_rate(&self, t: TownID) {
        if self.flags().test(TownFlag::CustomGrowth) {
            return;
        }
        let old_rate = self.growth_rate();
        self.set_growth_rate(self.get_normal_growth_rate());
        self.update_town_grow_counter(old_rate);
        (self.leaves.dirty_town)(u32::from(t.base()));
    }
    /// `UpdateTownGrowth`: update the growth state (whether the town is growing or not).
    fn update_town_growth(&self, t: TownID) {
        let world = crate::map_func::World::new(self.services);
        self.update_town_growth_rate(t);
        self.flags_reset(TownFlag::IsGrowing);
        (self.leaves.dirty_town)(u32::from(t.base()));
        if u32::from(self.growth_rate_setting()) == 0 && self.fund_buildings_months() == 0 {
            return;
        }
        if self.fund_buildings_months() == 0 {
            /* Check if all goals are reached for this town to grow (given we are not funding it) */
            for tae in TownAcceptanceEffect::TAE_BEGIN.to_underlying()
                ..TownAcceptanceEffect::TAE_END.to_underlying()
            {
                let i = usize::from(tae);
                match self.goal()[i] {
                    TOWN_GROWTH_WINTER => {
                        if crate::tile_map::tile_height_in(&world, self.xy())
                            >= u32::from(crate::snow_line::get_snow_line(self.services))
                            && self.received_old_act(i) == 0
                            && self.population() > 90
                        {
                            return;
                        }
                    }
                    TOWN_GROWTH_DESERT => {
                        if world.asserted({
                            let xy = self.xy();
                            move |m| crate::tile_map::get_tropic_zone(m, xy)
                        }) == TropicZone::TROPICZONE_DESERT
                            && self.received_old_act(i) == 0
                            && self.population() > 60
                        {
                            return;
                        }
                    }
                    goal => {
                        if goal > self.received_old_act(i) {
                            return;
                        }
                    }
                }
            }
        }
        if self.flags().test(TownFlag::CustomGrowth) {
            if self.growth_rate() != TOWN_GROWTH_RATE_NONE {
                self.flags_set(TownFlag::IsGrowing);
            }
            (self.leaves.dirty_town)(u32::from(t.base()));
            return;
        }
        if self.fund_buildings_months() == 0
            && self.count_active_stations() == 0
            && !chance16(self.services, 1, 12)
        {
            return;
        }
        self.flags_set(TownFlag::IsGrowing);
        (self.leaves.dirty_town)(u32::from(t.base()));
    }
}
fn engine<'a>(leaves: *const Leaves, services: *const Services) -> Engine<'a> {
    // SAFETY: Immutable native service tables remain live for each synchronous entry.
    let leaves = unsafe { &*leaves };
    let services = unsafe { &*services };
    Engine {
        road: std::ptr::null(),
        build_road,
        leaves,
        services,
        map: OnceCell::new(),
        owner: std::ptr::null_mut(),
        house_shell: OnceCell::new(),
    }
}
/// Town road building (`town_cmd.cpp`).
impl Engine<'_> {
    /// `GetTownRoadType`: the road type that towns should build at this current
    /// moment. They may have built a different type in the past.
    fn get_town_road_type(&self) -> RoadType {
        const ASSUME_MAX_SPEED: u16 = 50;
        let mut best_rt = RoadType::ROADTYPE_ROAD;
        let mut best_speed = None;
        for rt in crate::road::get_mask_for_road_tram_type(crate::road_type::RoadTramType::RTT_ROAD)
            .iter()
        {
            let rti = (self.leaves.road_info)(rt.to_underlying());
            /* Can town build this road. */
            if !rti.town_build {
                continue;
            }
            /* Not yet introduced at this date. */
            if crate::timer_game_calendar::is_introduction_date(rti.introduction_date)
                && rti.introduction_date > crate::timer_game_common::calendar_date()
            {
                continue;
            }
            let speed = if rti.max_speed == 0 {
                ASSUME_MAX_SPEED
            } else {
                rti.max_speed
            };
            if best_speed.is_some_and(|best| speed < best) {
                continue;
            }
            best_rt = rt;
            best_speed = Some(speed);
        }
        best_rt
    }
    /// `IsNeighbourRoadTile`: check for parallel road inside a given distance.
    /// Assuming a road from (tile - `TileOffsByDiagDir(dir)`) to tile, is there a
    /// parallel road left or right of it within distance `dist_multi`?
    fn is_neighbour_road_tile(&self, tile: TileIndex, dir: DiagDirection, dist_multi: u32) -> bool {
        if !self.is_valid_tile(tile) {
            return false;
        }
        /* Lookup table for the used diff values */
        let tid_lt = [
            self.map()
                .tile_offs_by_diag_dir(change_diag_dir(dir, DiagDirDiff::DIAGDIRDIFF_90RIGHT)),
            self.map()
                .tile_offs_by_diag_dir(change_diag_dir(dir, DiagDirDiff::DIAGDIRDIFF_90LEFT)),
            self.map().tile_offs_by_diag_dir(reverse_diag_dir(dir)),
        ];
        let dist_multi = (dist_multi + 1) * 4;
        for pos in 4..dist_multi {
            /* Go (pos / 4) tiles to the left or the right */
            let mut cur = tid_lt[usize::from(pos & 1 == 0)].wrapping_mul((pos / 4).cast_signed());
            /* Use the current tile as origin, or go one tile backwards */
            if pos & 2 != 0 {
                cur = cur.wrapping_add(tid_lt[2]);
            }
            /* Test for roadbit parallel to dir and facing towards the middle axis */
            if self.is_valid_tile(tile + cur)
                && self.get_town_road_bits(self.map().tile_add(tile, cur))
                    & diag_dir_to_road_bits(if pos & 2 != 0 {
                        dir
                    } else {
                        reverse_diag_dir(dir)
                    })
                    != RoadBits::ROAD_NONE
            {
                return true;
            }
        }
        false
    }
    /// `IsRoadAllowedHere`: check if a road is allowed on a given tile, extending
    /// the town in `dir`.
    fn is_road_allowed_here(&self, t: TownID, tile: TileIndex, dir: DiagDirection) -> bool {
        let world = crate::map_func::World::new(self.services);
        if self.map().distance_from_edge(tile, world.size_y()) == 0 {
            return false;
        }
        /* Prevent towns from building roads under bridges along the bridge. Looks silly. */
        if world.is_bridge_above(tile) && world.get_bridge_axis(tile) == diag_dir_to_axis(dir) {
            return false;
        }
        /* Check if there already is a road at this point? */
        if self.get_town_road_bits(tile) == RoadBits::ROAD_NONE {
            /* No, try if we are able to build a road piece there.
             * If that fails clear the land, and if that fails exit.
             * This is to make sure that we can build a road here later. */
            let rt = self.get_town_road_type();
            let rcmd = if dir == DiagDirection::DIAGDIR_NW || dir == DiagDirection::DIAGDIR_SE {
                RoadBits::ROAD_Y
            } else {
                RoadBits::ROAD_X
            };
            if !self.cmd_build_road(DC_AUTO_NO_WATER, tile, rcmd, rt, t)
                && !self.cmd_landscape_clear(DC_AUTO_NO_WATER, tile).success
            {
                return false;
            }
        }
        let cur_slope = if self.services.settings().build_on_slopes() {
            crate::movement::get_foundation_slope(self.services, tile).0
        } else {
            self.get_tile_slope(tile)
        };
        let ret = !self.is_neighbour_road_tile(
            tile,
            dir,
            if self.layout() == TownLayout::TL_ORIGINAL {
                1
            } else {
                2
            },
        );
        if cur_slope == Slope::SLOPE_FLAT {
            return ret;
        }
        /* If the tile is not a slope in the right direction, then
         * maybe terraform some. */
        let desired_slope = if dir == DiagDirection::DIAGDIR_NW || dir == DiagDirection::DIAGDIR_SE
        {
            Slope::SLOPE_NW
        } else {
            Slope::SLOPE_NE
        };
        if desired_slope != cur_slope && complement_slope(desired_slope) != cur_slope {
            if chance16(self.services, 1, 8) {
                let mut res = false;
                if !crate::genworld::generating() && chance16(self.services, 1, 10) {
                    /* Note: Do not replace "^ SLOPE_ELEVATED" with ComplementSlope(). The slope might be steep. */
                    let edges = if chance16(self.services, 1, 16) {
                        cur_slope
                    } else {
                        cur_slope ^ Slope::SLOPE_ELEVATED
                    };
                    res = self
                        .cmd_terraform_land(DC_EXECUTE_AUTO_NO_WATER, tile, edges, false)
                        .success;
                }
                if !res && chance16(self.services, 1, 3) {
                    /* We can consider building on the slope, though. */
                    return ret;
                }
            }
            return false;
        }
        ret
    }
    /// `TerraformTownTile`.
    fn terraform_town_tile(&self, tile: TileIndex, edges: Slope, dir: bool) -> bool {
        native_assert!(crate::map_func::World::new(self.services).assertions() => tile < self.services.map_size());

        let r = self.cmd_terraform_land(DC_AUTO_NO_WATER, tile, edges, dir);
        if !r.success || r.cost >= ((self.leaves.terraform_price)() + 2) * 8 {
            return false;
        }
        self.cmd_terraform_land(DC_EXECUTE_AUTO_NO_WATER, tile, edges, dir);
        true
    }
    /// `LevelTownLand`.
    fn level_town_land(&self, tile: TileIndex) {
        let world = crate::map_func::World::new(self.services);
        native_assert!(world.assertions() => tile < self.services.map_size());

        /* Don't terraform if land is plain or if there's a house there. */
        if world.is_tile_type(tile, TileType::MP_HOUSE) {
            return;
        }
        let tileh = self.get_tile_slope(tile);
        if tileh == Slope::SLOPE_FLAT {
            return;
        }
        /* First try up, then down */
        if !self.terraform_town_tile(tile, !tileh & Slope::SLOPE_ELEVATED, true) {
            self.terraform_town_tile(tile, tileh & Slope::SLOPE_ELEVATED, false);
        }
    }
    /// `GetTownRoadGridElement`: the `RoadBits` of a grid tile, growing towards
    /// `dir`, regarding the town's grid layout.
    fn get_town_road_grid_element(&self, tile: TileIndex, dir: DiagDirection) -> RoadBits {
        /* align the grid to the downtown */
        let grid_pos = self.map().tile_index_to_tile_index_diff_c(self.xy(), tile); // Vector from downtown to the tile
        let mut rcmd = RoadBits::ROAD_NONE;
        match self.layout() {
            TownLayout::TL_2X2_GRID => {
                if grid_pos.x % 3 == 0 {
                    rcmd |= RoadBits::ROAD_Y;
                }
                if grid_pos.y % 3 == 0 {
                    rcmd |= RoadBits::ROAD_X;
                }
            }
            TownLayout::TL_3X3_GRID => {
                if grid_pos.x % 4 == 0 {
                    rcmd |= RoadBits::ROAD_Y;
                }
                if grid_pos.y % 4 == 0 {
                    rcmd |= RoadBits::ROAD_X;
                }
            }
            _ => crate::services_assert::not_reached(),
        }
        /* Optimise only X-junctions */
        if rcmd != RoadBits::ROAD_ALL {
            return rcmd;
        }
        let rb_template = match self.get_tile_slope(tile) {
            Slope::SLOPE_W => RoadBits::ROAD_NW | RoadBits::ROAD_SW,
            Slope::SLOPE_SW => RoadBits::ROAD_Y | RoadBits::ROAD_SW,
            Slope::SLOPE_S => RoadBits::ROAD_SW | RoadBits::ROAD_SE,
            Slope::SLOPE_SE => RoadBits::ROAD_X | RoadBits::ROAD_SE,
            Slope::SLOPE_E => RoadBits::ROAD_SE | RoadBits::ROAD_NE,
            Slope::SLOPE_NE => RoadBits::ROAD_Y | RoadBits::ROAD_NE,
            Slope::SLOPE_N => RoadBits::ROAD_NE | RoadBits::ROAD_NW,
            Slope::SLOPE_NW => RoadBits::ROAD_X | RoadBits::ROAD_NW,
            Slope::SLOPE_STEEP_W
            | Slope::SLOPE_STEEP_S
            | Slope::SLOPE_STEEP_E
            | Slope::SLOPE_STEEP_N => RoadBits::ROAD_NONE,
            _ => RoadBits::ROAD_ALL,
        };
        /* Stop if the template is compatible to the growth dir */
        if diag_dir_to_road_bits(reverse_diag_dir(dir)) & rb_template != RoadBits::ROAD_NONE {
            return rb_template;
        }
        /* If not generate a straight road in the direction of the growth */
        diag_dir_to_road_bits(dir) | diag_dir_to_road_bits(reverse_diag_dir(dir))
    }
    /// `GrowTownWithExtraHouse`: check if there are enough neighbour house tiles
    /// next to the current tile. If there are enough add another house.
    fn grow_town_with_extra_house(
        &self,
        t: TownID,
        tile: TileIndex,
        modes: TownExpandModes,
    ) -> bool {
        let world = crate::map_func::World::new(self.services);
        /* We can't look further than that. */
        if self.map().distance_from_edge(tile, world.size_y()) == 0 {
            return false;
        }
        let mut counter = 0; // counts the house neighbour tiles

        /* Check the tiles E,N,W and S of the current tile for houses */
        for dir in DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END) {
            /* Count both void and house tiles for checking whether there
             * are enough houses in the area. This to make it likely that
             * houses get build up to the edge of the map. */
            if matches!(
                world.kind(self.map().tile_add_by_diag_dir(tile, dir)),
                TileType::MP_HOUSE | TileType::MP_VOID
            ) {
                counter += 1;
            }
            /* If there are enough neighbours stop here */
            if counter >= 3 {
                return self.try_build_town_house(t, tile, modes);
            }
        }
        false
    }
    /// `GrowTownWithRoad`: grow the town with a road piece.
    fn grow_town_with_road(&self, t: TownID, tile: TileIndex, rcmd: RoadBits) -> bool {
        let rt = self.get_town_road_type();
        self.cmd_build_road(DC_EXECUTE_AUTO_NO_WATER, tile, rcmd, rt, t)
    }
    /// `CanRoadContinueIntoNextTile`: check if a town road can be continued into
    /// the next tile. Road vehicle stations, bridges, and tunnels are fine, as
    /// long as they are facing the right direction.
    fn can_road_continue_into_next_tile(
        &self,
        t: TownID,
        tile: TileIndex,
        road_dir: DiagDirection,
    ) -> bool {
        let world = crate::map_func::World::new(self.services);
        let delta = self.map().tile_offs_by_diag_dir(road_dir); // +1 tile in the direction of the road
        let next_tile = tile + delta; // The tile beyond which must be connectable to the target tile
        let rt = self.get_town_road_type();
        /* Before we try anything, make sure the tile is on the map and not the void. */
        if !self.is_valid_tile(next_tile) {
            return false;
        }
        match world.kind(next_tile) {
            /* If the next tile is a bridge or tunnel, allow if it's continuing in the same direction. */
            TileType::MP_TUNNELBRIDGE => {
                return world.get_tunnel_bridge_transport_type(next_tile)
                    == TransportType::TRANSPORT_ROAD
                    && world.get_tunnel_bridge_direction(next_tile) == road_dir;
            }
            /* If the next tile is a station, allow if it's a road station facing the proper direction. Otherwise return false. */
            TileType::MP_STATION => {
                /* If the next tile is a road station, allow if it can be entered by the new tunnel/bridge, otherwise disallow. */
                if world.is_drive_through_stop_tile(next_tile) {
                    return world.get_drive_through_stop_axis(next_tile)
                        == diag_dir_to_axis(road_dir);
                }
                if world.is_bay_road_stop_tile(next_tile) {
                    return world.get_bay_road_stop_dir(next_tile) == reverse_diag_dir(road_dir);
                }
                return false;
            }
            /* If the next tile is a road depot, allow if it's facing the right way. */
            TileType::MP_ROAD => {
                return world.is_road_depot(next_tile)
                    && world.get_road_depot_direction(next_tile) == reverse_diag_dir(road_dir);
            }
            /* If the next tile is a railroad track, check if towns are allowed to build level crossings.
             * If level crossing are not allowed, reject the construction. Else allow DoCommand to determine if the rail track is buildable. */
            TileType::MP_RAILWAY => {
                if !self.allow_town_level_crossings() {
                    return false;
                }
            }
            _ => {}
        }
        /* If a road tile can be built, the construction is allowed. */
        let rcmd = diag_dir_to_road_bits(reverse_diag_dir(road_dir));
        self.cmd_build_road(DC_AUTO_NO_WATER, next_tile, rcmd, rt, t)
    }
    /// `GrowTownWithBridge`: at first we check if a bridge is reasonable. If so we
    /// check if we are able to build it.
    fn grow_town_with_bridge(&self, t: TownID, tile: TileIndex, bridge_dir: DiagDirection) -> bool {
        const TOWN_BRIDGE_LENGTH_CAP: u32 = 11;
        let world = crate::map_func::World::new(self.services);
        let slope = self.get_tile_slope(tile);
        /* Make sure the direction is compatible with the slope.
         * Well we check if the slope has an up bit set in the
         * reverse direction. */
        if slope != Slope::SLOPE_FLAT
            && slope & inclined_slope(bridge_dir, || crate::services_assert::not_reached())
                != Slope::SLOPE_FLAT
        {
            return false;
        }
        /* Assure that the bridge is connectable to the start side */
        if self.get_town_road_bits(
            self.map()
                .tile_add_by_diag_dir(tile, reverse_diag_dir(bridge_dir)),
        ) & diag_dir_to_road_bits(bridge_dir)
            == RoadBits::ROAD_NONE
        {
            return false;
        }
        /* We are in the right direction */
        let mut bridge_length = 0_u32; // This value stores the length of the possible bridge
        let mut bridge_tile = tile; // Used to store the other waterside

        let delta = self.map().tile_offs_by_diag_dir(bridge_dir);

        /* To prevent really small towns from building disproportionately
         * long bridges, make the max a function of its population. */
        let base_bridge_length = 5;
        let max_bridge_length =
            (self.population() / 1000 + base_bridge_length).min(TOWN_BRIDGE_LENGTH_CAP);
        let one_way_road = |tile: TileIndex| {
            world.is_normal_road_tile(tile)
                && world.get_disallowed_road_directions(tile) != DisallowedRoadDirections::DRD_NONE
        };
        if slope == Slope::SLOPE_FLAT {
            /* Bridges starting on flat tiles are only allowed when crossing rivers, rails or one-way roads. */
            loop {
                let length = bridge_length;
                bridge_length += 1;
                if length >= base_bridge_length {
                    /* Allow to cross rivers, not big lakes, nor large amounts of rails or one-way roads. */
                    return false;
                }
                bridge_tile += delta;
                if !(self.is_valid_tile(bridge_tile)
                    && ((world.is_water_tile(bridge_tile) && !world.is_sea(bridge_tile))
                        || world.is_plain_rail_tile(bridge_tile)
                        || one_way_road(bridge_tile)))
                {
                    break;
                }
            }
        } else {
            loop {
                let length = bridge_length;
                bridge_length += 1;
                if length >= max_bridge_length {
                    /* Ensure the bridge is not longer than the max allowed length. */
                    return false;
                }
                bridge_tile += delta;
                if !(self.is_valid_tile(bridge_tile)
                    && (world.is_water_tile(bridge_tile)
                        || world.is_plain_rail_tile(bridge_tile)
                        || one_way_road(bridge_tile)))
                {
                    break;
                }
            }
        }
        /* Don't allow a bridge where the start and end tiles are adjacent with no span between. */
        if bridge_length == 1 {
            return false;
        }
        /* Make sure the road can be continued past the bridge. At this point, bridge_tile holds the end tile of the bridge. */
        if !self.can_road_continue_into_next_tile(t, bridge_tile, bridge_dir) {
            return false;
        }
        /* If another parallel bridge exists nearby, this one would be redundant and shouldn't be built. We don't care about flat bridges. */
        if slope != Slope::SLOPE_FLAT {
            let map = self.map();
            let mut search = crate::spiral::hole(
                map.tile_x(tile),
                map.tile_y(tile),
                bridge_length,
                0,
                0,
                map.size_x(),
                world.size_y(),
            );
            while !search.is_end() {
                let at = map.tile_xy(search.x, search.y);
                /* Only consider bridge head tiles. */
                /* Only consider road bridges. */
                /* If the bridge is facing the same direction as the proposed bridge, we've found a redundant bridge. */
                if world.is_bridge_tile(at)
                    && world.get_tunnel_bridge_transport_type(at) == TransportType::TRANSPORT_ROAD
                    && self.get_tile_slope(at)
                        & inclined_slope(reverse_diag_dir(bridge_dir), || {
                            crate::services_assert::not_reached()
                        })
                        != Slope::SLOPE_FLAT
                {
                    return false;
                }
                search = search.advance(map.size_x(), world.size_y());
            }
        }
        for _times in 0..=22_u8 {
            let bridge_type = self.services.random_range(MAX_BRIDGES - 1);
            /* Can we actually build the bridge? */
            let rt = self.get_town_road_type();
            if (self.leaves.build_bridge)(
                tile.base(),
                bridge_tile.base(),
                bridge_type,
                u32::from(rt.to_underlying()),
                0,
            ) {
                (self.leaves.build_bridge)(
                    tile.base(),
                    bridge_tile.base(),
                    bridge_type,
                    u32::from(rt.to_underlying()),
                    1,
                );
                return true;
            }
        }
        /* Quit if it selecting an appropriate bridge type fails a large number of times. */
        false
    }
    /// `GrowTownWithTunnel`: first we check if a tunnel is reasonable. If so we
    /// check if we are able to build it.
    fn grow_town_with_tunnel(&self, t: TownID, tile: TileIndex, tunnel_dir: DiagDirection) -> bool {
        /* Only consider building a tunnel if the starting tile is sloped properly. */
        if self.get_tile_slope(tile)
            != inclined_slope(tunnel_dir, || crate::services_assert::not_reached())
        {
            return false;
        }
        /* Assure that the tunnel is connectable to the start side */
        if self.get_town_road_bits(
            self.map()
                .tile_add_by_diag_dir(tile, reverse_diag_dir(tunnel_dir)),
        ) & diag_dir_to_road_bits(tunnel_dir)
            == RoadBits::ROAD_NONE
        {
            return false;
        }
        let delta = self.map().tile_offs_by_diag_dir(tunnel_dir);

        /* There are two conditions for building tunnels: Under a mountain and under an obstruction. */
        let max_tunnel_length = if self.can_road_continue_into_next_tile(t, tile, tunnel_dir) {
            /* Only tunnel under a mountain if the slope is continuous for at least 4 tiles. We want tunneling to be a last resort for large hills. */
            let mut slope_tile = tile;
            for _tiles in 0..4_u8 {
                if !self.is_valid_tile(slope_tile) {
                    return false;
                }
                let slope = self.get_tile_slope(slope_tile);
                if slope != inclined_slope(tunnel_dir, || crate::services_assert::not_reached())
                    && !is_steep_slope(slope)
                    && !is_slope_with_one_corner_raised(slope)
                {
                    return false;
                }
                slope_tile += delta;
            }
            /* More population means longer tunnels, but make sure we can at least cover the smallest mountain which necessitates tunneling. */
            self.population() / 1000 + 7
        } else {
            /* When tunneling under an obstruction, the length limit is 5, enough to tunnel under a four-track railway. */
            5
        };
        let mut tunnel_length = 0_u8;
        let mut tunnel_tile = tile; // Iterator to store the other end tile of the tunnel.

        /* Find the end tile of the tunnel for length and continuation checks. */
        loop {
            let length = tunnel_length;
            tunnel_length = tunnel_length.wrapping_add(1);
            if u32::from(length) >= max_tunnel_length {
                return false;
            }
            tunnel_tile += delta;
            /* The tunnel ends when start and end tiles are the same height. */
            if !self.is_valid_tile(tunnel_tile)
                || self.get_tile_z(tile) == self.get_tile_z(tunnel_tile)
            {
                break;
            }
        }
        /* Don't allow a tunnel where the start and end tiles are adjacent. */
        if tunnel_length == 1 {
            return false;
        }
        /* Make sure the road can be continued past the tunnel. At this point, tunnel_tile holds the end tile of the tunnel. */
        if !self.can_road_continue_into_next_tile(t, tunnel_tile, tunnel_dir) {
            return false;
        }
        /* Attempt to build the tunnel. Return false if it fails to let the town build a road instead. */
        let rt = self.get_town_road_type();
        if (self.leaves.build_tunnel)(tile.base(), u32::from(rt.to_underlying()), 0) {
            (self.leaves.build_tunnel)(tile.base(), u32::from(rt.to_underlying()), 1);
            return true;
        }
        false
    }
    /// `RoadTypesAllowHouseHere`: whether at least one surrounding road type
    /// allows building a house here.
    fn road_types_allow_house_here(&self, t: TileIndex) -> bool {
        const TILES: [(i32, i32); 8] = [
            (-1, -1),
            (-1, 0),
            (-1, 1),
            (0, -1),
            (0, 1),
            (1, -1),
            (1, 0),
            (1, 1),
        ];
        let world = crate::map_func::World::new(self.services);
        let mut allow = false;
        for (x, y) in TILES {
            let cur_tile = t + self.map().diff(x, y);
            if !self.is_valid_tile(cur_tile) {
                continue;
            }
            if !(world.is_tile_type(cur_tile, TileType::MP_ROAD)
                || world.is_any_road_stop_tile(cur_tile))
            {
                continue;
            }
            allow = true;
            let road_rt = world.get_road_type_road(cur_tile);
            if road_rt != RoadType::INVALID_ROADTYPE
                && !crate::road::get_road_type_info(
                    crate::type_availability::services(self.services),
                    road_rt,
                )
                .flags()
                .test(RoadTypeFlag::NoHouses)
            {
                return true;
            }
        }
        /* If no road was found surrounding the tile we can allow building the house since there is
         * nothing which forbids it, if a road was found but the execution reached this point, then
         * all the found roads don't allow houses to be built */
        !allow
    }
    /// `TownCanGrowRoad`: whether the tile's road type doesn't prevent extending the road.
    fn town_can_grow_road(&self, tile: TileIndex) -> bool {
        let world = crate::map_func::World::new(self.services);
        if !world.is_tile_type(tile, TileType::MP_ROAD) {
            return true;
        }
        /* Allow extending on roadtypes which can be built by town, or if the road type matches the type the town will build. */
        let rt = world.get_road_type_road(tile);
        crate::road::get_road_type_info(crate::type_availability::services(self.services), rt)
            .flags()
            .test(RoadTypeFlag::TownBuild)
            || self.get_town_road_type() == rt
    }
    /// `CanFollowRoad`: whether a road can be followed or is a dead end that can
    /// not be extended to the next tile. This only checks trivial but often cases.
    fn can_follow_road(&self, tile: TileIndex, dir: DiagDirection, modes: TownExpandModes) -> bool {
        let world = crate::map_func::World::new(self.services);
        let target_tile = tile + self.map().tile_offs_by_diag_dir(dir);
        if !self.is_valid_tile(target_tile) || world.has_tile_water_ground(target_tile) {
            return false;
        }
        let target_rb = self.get_town_road_bits(target_tile);
        if town_allowed_to_build_roads(modes) {
            /* Check whether a road connection exists or can be build. */
            match world.kind(target_tile) {
                TileType::MP_ROAD => target_rb != RoadBits::ROAD_NONE,
                TileType::MP_STATION => world.is_drive_through_stop_tile(target_tile),
                TileType::MP_TUNNELBRIDGE => {
                    world.get_tunnel_bridge_transport_type(target_tile)
                        == TransportType::TRANSPORT_ROAD
                }
                TileType::MP_HOUSE | TileType::MP_INDUSTRY | TileType::MP_OBJECT => false,
                /* Checked for void and water earlier */
                _ => true,
            }
        } else {
            /* Check whether a road connection already exists,
             * and it leads somewhere else. */
            let back_rb = diag_dir_to_road_bits(reverse_diag_dir(dir));
            target_rb & back_rb != RoadBits::ROAD_NONE
                && target_rb & !back_rb != RoadBits::ROAD_NONE
        }
    }
}
/// `TownAllowedToBuildRoads`.
fn town_allowed_to_build_roads(modes: TownExpandModes) -> bool {
    modes.test(TownExpandMode::Roads)
}
/// Town growth (`town_cmd.cpp`).
impl Engine<'_> {
    /// `GrowTownInTile`: grow the given town. There are at the moment 3 possible
    /// ways for the town expansion:
    /// - Generate a random tile and check if there is a road allowed
    ///   (`TL_ORIGINAL`, `TL_BETTER_ROADS`)
    /// - Check if the town geometry allows a road and which one
    ///   (`TL_2X2_GRID`, `TL_3X3_GRID`)
    /// - Forbid roads, only build houses
    fn grow_town_in_tile(
        &self,
        t1: TownID,
        tile_ptr: &mut TileIndex,
        cur_rb: RoadBits,
        mut target_dir: DiagDirection,
        modes: TownExpandModes,
    ) -> TownGrowthResult {
        let world = crate::map_func::World::new(self.services);
        let mut rcmd; // RoadBits for the road construction command
        let tile = *tile_ptr; // The main tile on which we base our growth

        native_assert!(world.assertions() => tile < self.services.map_size());

        let layout = self.layout();
        if cur_rb == RoadBits::ROAD_NONE {
            /* Tile has no road.
             * We will return TownGrowthResult::SearchStopped to say that this is the last iteration. */
            if !town_allowed_to_build_roads(modes) {
                return TownGrowthResult::SearchStopped;
            }
            if !self.allow_town_level_crossings() && world.is_tile_type(tile, TileType::MP_RAILWAY)
            {
                return TownGrowthResult::SearchStopped;
            }
            /* Remove hills etc */
            if !self.services.settings().build_on_slopes() || chance16(self.services, 1, 6) {
                self.level_town_land(tile);
            }
            /* Is a road allowed here? */
            match layout {
                TownLayout::TL_3X3_GRID | TownLayout::TL_2X2_GRID => {
                    rcmd = self.get_town_road_grid_element(tile, target_dir);
                    if rcmd == RoadBits::ROAD_NONE {
                        return TownGrowthResult::SearchStopped;
                    }
                }
                TownLayout::TL_BETTER_ROADS | TownLayout::TL_ORIGINAL => {
                    if !self.is_road_allowed_here(t1, tile, target_dir) {
                        return TownGrowthResult::SearchStopped;
                    }
                    let source_dir = reverse_diag_dir(target_dir);
                    if chance16(self.services, 1, 4) {
                        /* Randomize a new target dir */
                        target_dir = self.random_diag_dir();
                        while target_dir == source_dir {
                            target_dir = self.random_diag_dir();
                        }
                    }
                    let next_tile = self.map().tile_add_by_diag_dir(tile, target_dir);
                    if !self.is_road_allowed_here(t1, next_tile, target_dir) {
                        /* A road is not allowed to continue the randomized road,
                         *  return if the road we're trying to build is curved. */
                        if target_dir != reverse_diag_dir(source_dir) {
                            return TownGrowthResult::SearchStopped;
                        }
                        /* Return if neither side of the new road is a house */
                        let right = change_diag_dir(target_dir, DiagDirDiff::DIAGDIRDIFF_90RIGHT);
                        let left = change_diag_dir(target_dir, DiagDirDiff::DIAGDIRDIFF_90LEFT);
                        if !world.is_tile_type(
                            self.map().tile_add_by_diag_dir(tile, right),
                            TileType::MP_HOUSE,
                        ) && !world.is_tile_type(
                            self.map().tile_add_by_diag_dir(tile, left),
                            TileType::MP_HOUSE,
                        ) {
                            return TownGrowthResult::SearchStopped;
                        }
                        /* That means that the road is only allowed if there is a house
                         *  at any side of the new road. */
                    }
                    rcmd = diag_dir_to_road_bits(target_dir) | diag_dir_to_road_bits(source_dir);
                }
                _ => crate::services_assert::not_reached(),
            }
        } else if target_dir < DiagDirection::DIAGDIR_END
            && cur_rb & diag_dir_to_road_bits(reverse_diag_dir(target_dir)) == RoadBits::ROAD_NONE
        {
            if !self.town_can_grow_road(tile) {
                return TownGrowthResult::Continue;
            }
            if !town_allowed_to_build_roads(modes) {
                return TownGrowthResult::SearchStopped;
            }
            /* Continue building on a partial road.
             * Should be always OK, so we only generate
             * the fitting RoadBits */
            match layout {
                TownLayout::TL_3X3_GRID | TownLayout::TL_2X2_GRID => {
                    rcmd = self.get_town_road_grid_element(tile, target_dir);
                }
                TownLayout::TL_BETTER_ROADS | TownLayout::TL_ORIGINAL => {
                    rcmd = diag_dir_to_road_bits(reverse_diag_dir(target_dir));
                }
                _ => crate::services_assert::not_reached(),
            }
        } else {
            let mut allow_house = true; // Value which decides if we want to construct a house

            /* Reached a tunnel/bridge? Then continue at the other side of it, unless
             * it is the starting tile. Half the time, we stay on this side then.*/
            if world.is_tile_type(tile, TileType::MP_TUNNELBRIDGE) {
                if world.get_tunnel_bridge_transport_type(tile) == TransportType::TRANSPORT_ROAD
                    && (target_dir != DiagDirection::DIAGDIR_END || chance16(self.services, 1, 2))
                {
                    *tile_ptr = world.get_other_tunnel_bridge_end(tile);
                }
                return TownGrowthResult::Continue;
            }
            /* Possibly extend the road in a direction.
             * Randomize a direction and if it has a road, bail out. */
            target_dir = self.random_diag_dir();
            let target_rb = diag_dir_to_road_bits(target_dir);
            // position of a possible house
            let house_tile = if cur_rb & target_rb == RoadBits::ROAD_NONE {
                self.map().tile_add_by_diag_dir(tile, target_dir)
            } else {
                /* If it's a road turn possibly build a house in a corner.
                 * Use intersection with straight road as an indicator
                 * that we randomised corner house position.
                 * A turn (and we check for that later) always has only
                 * one common bit with a straight road so it has the same
                 * chance to be chosen as the house on the side of a road.
                 */
                if cur_rb & RoadBits::ROAD_X != target_rb {
                    return TownGrowthResult::Continue;
                }
                /* Check whether it is a turn and if so determine
                 * position of the corner tile */
                let Some(house_tile) = self.road_turn_corner_tile(tile, cur_rb) else {
                    return TownGrowthResult::Continue; // not a turn
                };
                target_dir = DiagDirection::DIAGDIR_END;
                house_tile
            };
            /* Don't walk into water. */
            if world.has_tile_water_ground(house_tile) || !self.is_valid_tile(house_tile) {
                return TownGrowthResult::Continue;
            }
            let mut result = TownGrowthResult::Continue;
            rcmd = RoadBits::ROAD_NONE;
            if target_dir != DiagDirection::DIAGDIR_END && town_allowed_to_build_roads(modes) {
                match layout {
                    TownLayout::TL_3X3_GRID | TownLayout::TL_2X2_GRID => {
                        // TL_3X3_GRID: Use 2x2 grid afterwards!
                        if layout == TownLayout::TL_3X3_GRID
                            && self.grow_town_with_extra_house(
                                t1,
                                self.map().tile_add_by_diag_dir(house_tile, target_dir),
                                modes,
                            )
                        {
                            result = TownGrowthResult::Succeed;
                        }
                        rcmd = self.get_town_road_grid_element(tile, target_dir);
                        allow_house = rcmd & target_rb == RoadBits::ROAD_NONE;
                    }
                    TownLayout::TL_BETTER_ROADS | TownLayout::TL_ORIGINAL => {
                        // TL_BETTER_ROADS: Use original afterwards!
                        if layout == TownLayout::TL_BETTER_ROADS
                            && self.grow_town_with_extra_house(
                                t1,
                                self.map().tile_add_by_diag_dir(house_tile, target_dir),
                                modes,
                            )
                        {
                            result = TownGrowthResult::Succeed;
                        }
                        /* Allow a house at the edge. 60% chance or
                         * always ok if no road allowed. */
                        rcmd = target_rb;
                        allow_house = !self.is_road_allowed_here(t1, house_tile, target_dir)
                            || chance16(self.services, 6, 10);
                    }
                    _ => crate::services_assert::not_reached(),
                }
            }
            allow_house &= self.road_types_allow_house_here(house_tile);
            if allow_house {
                /* Build a house, but not if there already is a house there. */
                if !world.is_tile_type(house_tile, TileType::MP_HOUSE) {
                    /* Level the land if possible */
                    if chance16(self.services, 1, 6) {
                        self.level_town_land(house_tile);
                    }
                    /* And build a house.
                     * Set result to -1 if we managed to build it. */
                    if self.try_build_town_house(t1, house_tile, modes) {
                        result = TownGrowthResult::Succeed;
                    }
                }
                return result;
            }
            if !self.town_can_grow_road(tile) {
                return result;
            }
        }
        /* Return if a water tile */
        if world.has_tile_water_ground(tile) {
            return TownGrowthResult::SearchStopped;
        }
        /* Make the roads look nicer */
        rcmd = crate::road::clean_up_road_bits(self.services, tile, rcmd);
        if rcmd == RoadBits::ROAD_NONE {
            return TownGrowthResult::SearchStopped;
        }
        /* Only use the target direction for bridges and tunnels to ensure they're connected.
         * The target_dir is as computed previously according to town layout, so
         * it will match it perfectly. */
        if self.grow_town_with_bridge(t1, tile, target_dir)
            || self.grow_town_with_tunnel(t1, tile, target_dir)
            || self.grow_town_with_road(t1, tile, rcmd)
        {
            return TownGrowthResult::Succeed;
        }
        TownGrowthResult::SearchStopped
    }
    /// `GrowTownInTile`'s corner tile of a road turn, or `None` if `cur_rb` is not a turn.
    fn road_turn_corner_tile(&self, tile: TileIndex, cur_rb: RoadBits) -> Option<TileIndex> {
        match cur_rb {
            RoadBits::ROAD_N => Some(self.map().tile_add_by_dir(tile, Direction::DIR_S)),
            RoadBits::ROAD_S => Some(self.map().tile_add_by_dir(tile, Direction::DIR_N)),
            RoadBits::ROAD_E => Some(self.map().tile_add_by_dir(tile, Direction::DIR_W)),
            RoadBits::ROAD_W => Some(self.map().tile_add_by_dir(tile, Direction::DIR_E)),
            _ => None,
        }
    }
    /// `GrowTownAtRoad`: try to grow a town at a given road tile.
    fn grow_town_at_road(&self, t: TownID, mut tile: TileIndex, modes: TownExpandModes) -> bool {
        let world = crate::map_func::World::new(self.services);
        /* Special case.
         * @see GrowTownInTile Check the else if
         */
        let mut target_dir = DiagDirection::DIAGDIR_END; // The direction in which we want to extend the town

        native_assert!(world.assertions() => tile < self.services.map_size());

        /* Number of times to search.
         * Better roads, 2X2 and 3X3 grid grow quite fast so we give
         * them a little handicap. */
        let mut iterations = match self.layout() {
            TownLayout::TL_BETTER_ROADS => (10 + self.num_houses().wrapping_mul(2) / 9) as i32,
            TownLayout::TL_3X3_GRID | TownLayout::TL_2X2_GRID => {
                (10 + self.num_houses().wrapping_mul(1) / 9) as i32
            }
            _ => (10 + self.num_houses().wrapping_mul(4) / 9) as i32,
        };
        loop {
            let mut cur_rb = self.get_town_road_bits(tile); // The RoadBits of the current tile

            /* Try to grow the town from this point */
            match self.grow_town_in_tile(t, &mut tile, cur_rb, target_dir, modes) {
                TownGrowthResult::Succeed => return true,
                TownGrowthResult::SearchStopped => iterations = 0,
                _ => {}
            }
            /* Exclude the source position from the bitmask
             * and return if no more road blocks available */
            if is_valid_diag_direction(target_dir) {
                cur_rb &= !diag_dir_to_road_bits(reverse_diag_dir(target_dir));
            }
            if cur_rb == RoadBits::ROAD_NONE {
                return false;
            }
            if world.is_tile_type(tile, TileType::MP_TUNNELBRIDGE) {
                /* Only build in the direction away from the tunnel or bridge. */
                target_dir = reverse_diag_dir(world.get_tunnel_bridge_direction(tile));
            } else {
                /* Select a random bit from the blockmask, walk a step
                 * and continue the search from there. */
                loop {
                    if cur_rb == RoadBits::ROAD_NONE {
                        return false;
                    }
                    let target_bits = loop {
                        target_dir = self.random_diag_dir();
                        let target_bits = diag_dir_to_road_bits(target_dir);
                        if cur_rb & target_bits != RoadBits::ROAD_NONE {
                            break target_bits;
                        }
                    };
                    cur_rb &= !target_bits;
                    if self.can_follow_road(tile, target_dir, modes) {
                        break;
                    }
                }
            }
            tile = self.map().tile_add_by_diag_dir(tile, target_dir);
            if world.is_tile_type(tile, TileType::MP_ROAD)
                && !world.is_road_depot(tile)
                && world.has_tile_road_type(tile, RoadTramType::RTT_ROAD)
            {
                /* Don't allow building over roads of other cities */
                if world.is_road_owner(tile, RoadTramType::RTT_ROAD, Owner::OWNER_TOWN)
                    && TownID::from_base((self.services.town_index)(tile.base())) != t
                {
                    return false;
                } else if world.is_road_owner(tile, RoadTramType::RTT_ROAD, Owner::OWNER_NONE)
                    && (self.leaves.environment.editor)()
                {
                    /* If we are in the SE, and this road-piece has no town owner yet, it just found an
                     * owner :) (happy happy happy road now) */
                    (self.leaves.set_road_town)(tile.base(), u32::from(t.base()));
                }
            }
            /* Max number of times is checked. */
            iterations -= 1;
            if iterations < 0 {
                break;
            }
        }
        false
    }
    /// `GenRandomRoadBits`: a random road block. The probability of a straight
    /// road is somewhat higher than a curved.
    fn gen_random_road_bits(&self) -> RoadBits {
        let r = self.services.random();
        let a = gb(r, 0, 2);
        let mut b = gb(r, 8, 2);
        if a == b {
            b ^= 2;
        }
        RoadBits::from_underlying(
            ((u32::from(RoadBits::ROAD_NW.to_underlying()) << a)
                + (u32::from(RoadBits::ROAD_NW.to_underlying()) << b)) as u8,
        )
    }
    /// `GrowTown`: whether we successfully grew the town with a road or house.
    fn grow_town(&self, t: TownID, modes: TownExpandModes) -> bool {
        const TOWN_COORD_MOD: [TileIndexDiffC; 13] = [
            TileIndexDiffC { x: -1, y: 0 },
            TileIndexDiffC { x: 1, y: 1 },
            TileIndexDiffC { x: 1, y: -1 },
            TileIndexDiffC { x: -1, y: -1 },
            TileIndexDiffC { x: -1, y: 0 },
            TileIndexDiffC { x: 0, y: 2 },
            TileIndexDiffC { x: 2, y: 0 },
            TileIndexDiffC { x: 0, y: -2 },
            TileIndexDiffC { x: -1, y: -1 },
            TileIndexDiffC { x: -2, y: 2 },
            TileIndexDiffC { x: 2, y: 2 },
            TileIndexDiffC { x: 2, y: -2 },
            TileIndexDiffC { x: 0, y: 0 },
        ];
        let world = crate::map_func::World::new(self.services);
        /* Current "company" is a town */
        // Ordinary shared commands are noexcept; restore the original company on each return.
        // The exchange service carries the saved `CompanyID` in its base integer.
        let cur_company = CompanyID::from_base((self.leaves.exchange_company)(u32::from(
            Owner::OWNER_TOWN.base(),
        )) as u8);
        let mut tile = self.xy(); // The tile we are working with ATM

        /* Find a road that we can base the construction on. */
        for ptr in TOWN_COORD_MOD {
            if self.get_town_road_bits(tile) != RoadBits::ROAD_NONE {
                let success = self.grow_town_at_road(t, tile, modes);
                (self.leaves.exchange_company)(u32::from(cur_company.base()));
                return success;
            }
            tile = self
                .map()
                .tile_add_xy(tile, i32::from(ptr.x), i32::from(ptr.y));
        }
        /* No road available, try to build a random road block by
         * clearing some land and then building a road there. */
        if town_allowed_to_build_roads(modes) {
            tile = self.xy();
            for ptr in TOWN_COORD_MOD {
                /* Only work with plain land that not already has a house */
                if !world.is_tile_type(tile, TileType::MP_HOUSE)
                    && world.tile_flat(tile)
                    && self.cmd_landscape_clear(DC_AUTO_NO_WATER, tile).success
                {
                    let rt = self.get_town_road_type();
                    self.cmd_build_road(DC_EXECUTE_AUTO, tile, self.gen_random_road_bits(), rt, t);
                    (self.leaves.exchange_company)(u32::from(cur_company.base()));
                    return true;
                }
                tile = self
                    .map()
                    .tile_add_xy(tile, i32::from(ptr.x), i32::from(ptr.y));
            }
        }
        (self.leaves.exchange_company)(u32::from(cur_company.base()));
        false
    }
}
/// House construction (`town_cmd.cpp`).
impl Engine<'_> {
    /// `TownLayoutAllowsHouseHere`: whether the current town layout allows building here.
    fn town_layout_allows_house_here(&self, tile: TileIndex, modes: TownExpandModes) -> bool {
        if !modes.test(TownExpandMode::Buildings) {
            return false;
        }
        /* Allow towns everywhere when we don't build roads */
        if !town_allowed_to_build_roads(modes) {
            return true;
        }
        let grid_pos = self.map().tile_index_to_tile_index_diff_c(self.xy(), tile);
        match self.layout() {
            TownLayout::TL_2X2_GRID => grid_pos.x % 3 != 0 && grid_pos.y % 3 != 0,
            TownLayout::TL_3X3_GRID => grid_pos.x % 4 != 0 && grid_pos.y % 4 != 0,
            _ => true,
        }
    }
    /// `TownLayoutAllows2x2HouseHere`: whether the current town layout allows a
    /// 2x2 building here.
    fn town_layout_allows_2x2_house_here(&self, tile: TileIndex, modes: TownExpandModes) -> bool {
        if !modes.test(TownExpandMode::Buildings) {
            return false;
        }
        /* Allow towns everywhere when we don't build roads */
        if !town_allowed_to_build_roads(modes) {
            return true;
        }
        /* Compute relative position of tile. (Positive offsets are towards north) */
        let grid_pos = self.map().tile_index_to_tile_index_diff_c(self.xy(), tile);
        match self.layout() {
            TownLayout::TL_2X2_GRID => {
                matches!(grid_pos.x % 3, 2 | -1) && matches!(grid_pos.y % 3, 2 | -1)
            }
            TownLayout::TL_3X3_GRID => grid_pos.x & 3 >= 2 && grid_pos.y & 3 >= 2,
            _ => true,
        }
    }
    /// `CanBuildHouseHere`: whether a house can be built here, based on slope,
    /// whether there's a bridge above, and if we can clear the land.
    fn can_build_house_here(&self, tile: TileIndex, noslope: bool) -> bool {
        /* cannot build on these slopes... */
        let slope = self.get_tile_slope(tile);
        if (noslope && slope != Slope::SLOPE_FLAT) || is_steep_slope(slope) {
            return false;
        }
        /* at least one RoadTypes allow building the house here? */
        if !self.road_types_allow_house_here(tile) {
            return false;
        }
        /* building under a bridge? */
        if crate::map_func::World::new(self.services).is_bridge_above(tile) {
            return false;
        }
        /* can we clear the land? */
        self.cmd_landscape_clear(DC_AUTO_NO_WATER, tile).success
    }
    /// `CheckBuildHouseSameZ`: whether a tile where we want to build a multi-tile
    /// house has an appropriate max Z.
    fn check_build_house_same_z(&self, tile: TileIndex, z: i32, noslope: bool) -> bool {
        if !self.can_build_house_here(tile, noslope) {
            return false;
        }
        /* if building on slopes is allowed, there will be flattening foundation (to tile max z) */
        self.get_tile_max_z(tile) == z
    }
    /// `CheckFree2x2Area`: whether a house of size 2x2 can be built at this tile.
    fn check_free_2x2_area(&self, mut tile: TileIndex, z: i32, noslope: bool) -> bool {
        /* we need to check this tile too because we can be at different tile now */
        if !self.check_build_house_same_z(tile, z, noslope) {
            return false;
        }
        for d in DiagDirection::range(DiagDirection::DIAGDIR_SE, DiagDirection::DIAGDIR_END) {
            tile += self.map().tile_offs_by_diag_dir(d);
            if !self.check_build_house_same_z(tile, z, noslope) {
                return false;
            }
        }
        true
    }
    /// `CheckTownBuild2House`: whether a 1x2 or 2x1 building is allowed here,
    /// accounting for road layout and tile heights. Also, tests both building
    /// positions that occupy this tile.
    fn check_town_build_2_house(
        &self,
        tile: &mut TileIndex,
        maxz: i32,
        noslope: bool,
        second: DiagDirection,
        modes: TownExpandModes,
    ) -> bool {
        /* 'tile' is already checked in BuildTownHouse() - CanBuildHouseHere() and slope test */
        let mut tile2 = *tile + self.map().tile_offs_by_diag_dir(second);
        if self.town_layout_allows_house_here(tile2, modes)
            && self.check_build_house_same_z(tile2, maxz, noslope)
        {
            return true;
        }
        tile2 = *tile + self.map().tile_offs_by_diag_dir(reverse_diag_dir(second));
        if self.town_layout_allows_house_here(tile2, modes)
            && self.check_build_house_same_z(tile2, maxz, noslope)
        {
            *tile = tile2;
            return true;
        }
        false
    }
    /// `CheckTownBuild2x2House`: whether a 2x2 building is allowed here,
    /// accounting for road layout and tile heights. Also, tests all four building
    /// positions that occupy this tile.
    fn check_town_build_2x2_house(
        &self,
        tile: &mut TileIndex,
        maxz: i32,
        noslope: bool,
        modes: TownExpandModes,
    ) -> bool {
        let mut tile2 = *tile;
        // 'd' goes through DIAGDIR_SE, DIAGDIR_SW, DIAGDIR_NW, DIAGDIR_END
        let mut d = DiagDirection::DIAGDIR_SE;
        loop {
            if self.town_layout_allows_2x2_house_here(tile2, modes)
                && self.check_free_2x2_area(tile2, maxz, noslope)
            {
                *tile = tile2;
                return true;
            }
            if d == DiagDirection::DIAGDIR_END {
                break;
            }
            tile2 += self.map().tile_offs_by_diag_dir(reverse_diag_dir(d)); // go clockwise
            d.increment();
        }
        false
    }
    /// `ClearMakeHouseTile`: clear the tile and build a house or house part.
    fn clear_make_house_tile(
        &self,
        tile: TileIndex,
        t: TownID,
        house: HouseID,
        c: HouseConstruction,
    ) {
        let cc = self.cmd_landscape_clear(DC_EXECUTE_AUTO_NO_WATER, tile);
        native_assert!(cc.success);
        // SAFETY: One field-sized load of the spec (`house.rs`).
        let class = unsafe { (*HouseSpec::get(house)).class_id };
        // SAFETY: Entry resolved the live town once. Count borrows end here,
        // before map writes or callbacks can reenter and mutate the owner.
        unsafe { increase_building(self.owner, house, class) };
        (self.leaves.make_house)(
            tile.base(),
            u32::from(t.base()),
            u32::from(house),
            u32::from(c.counter)
                | (u32::from(c.stage) << 8)
                | (u32::from(c.random_bits) << 16)
                | (u32::from(c.is_protected) << 24),
        );
        if house::building_flags(house).test(BuildingFlag::IsAnimated) {
            crate::animated_tile::add_animated_tile(tile, false);
        }
        (self.services.mark_dirty)(tile.base());
    }
    /// `MakeTownHouse`: write house information into the map. For multi-tile
    /// houses, all tiles are marked; `tile` is the northern-most tile.
    fn make_town_house(
        &self,
        tile: TileIndex,
        t: TownID,
        mut house: HouseID,
        c: HouseConstruction,
    ) {
        let size = house::building_flags(house);
        self.clear_make_house_tile(tile, t, house, c);
        if size.any(BuildingFlags::BUILDING_2_TILES_Y) {
            house += 1;
            self.clear_make_house_tile(tile + self.map().diff(0, 1), t, house, c);
        }
        if size.any(BuildingFlags::BUILDING_2_TILES_X) {
            house += 1;
            self.clear_make_house_tile(tile + self.map().diff(1, 0), t, house, c);
        }
        if size.any(BuildingFlags::BUILDING_HAS_4_TILES) {
            house += 1;
            self.clear_make_house_tile(tile + self.map().diff(1, 1), t, house, c);
        }
        let area = crate::tilearea::TileArea {
            tile,
            w: if size.any(BuildingFlags::BUILDING_2_TILES_X) {
                2
            } else {
                1
            },
            h: if size.any(BuildingFlags::BUILDING_2_TILES_Y) {
                2
            } else {
                1
            },
        };
        let list = stations_near(self.owner);
        crate::station::for_all_stations_around_tiles(
            area,
            &crate::station::Ctx::from_shared(self.services),
            |near, _| {
                // SAFETY: Live town owner; immediate mutation.
                unsafe { (*list).insert(near.station, near.id) };
                true
            },
        );
    }
    /// `BuildTownHouse`: build a house at this tile, for the town `t`.
    fn build_town_house(&self, t: TownID, args: BuildTownHouse) {
        let BuildTownHouse {
            tile,
            hs,
            house,
            random_bits,
            house_completed,
            is_protected,
        } = args;
        /* build the house */
        self.set_num_houses(self.num_houses().wrapping_add(1));
        let mut construction_counter = 0;
        let mut construction_stage = 0;
        if crate::genworld::generating() || (self.leaves.environment.editor)() || house_completed {
            let construction_random = self.services.random();
            construction_stage = TOWN_HOUSE_COMPLETED;
            if crate::genworld::generating()
                // SAFETY: The spec storage's contract (`house.rs`); `hs` is the caller's live
                // spec, which the construction callbacks do not move; field-sized loads.
                && !unsafe { (*hs).extra_flags }.test(HouseExtraFlag::BuildingIsHistorical)
                && chance16(self.services, 1, 7)
            {
                construction_stage = gb(construction_random, 0, 2) as u8;
            }
            if construction_stage == TOWN_HOUSE_COMPLETED {
                // SAFETY: Owner mutation ends before possible presentation reentry.
                unsafe {
                    change_population(
                        self.leaves,
                        self.owner,
                        || self.town_shell(t),
                        t,
                        i32::from((*hs).population),
                    );
                }
            } else {
                construction_counter = gb(construction_random, 2, 2) as u8;
            }
        }
        self.make_town_house(
            tile,
            t,
            house,
            HouseConstruction {
                counter: construction_counter,
                stage: construction_stage,
                random_bits,
                is_protected,
            },
        );
        // SAFETY: Pure immediate owner mutation, without native callbacks.
        unsafe {
            update_town_radius(self.owner);
        }
        self.update_town_growth_rate(t);
        // SAFETY: As above.
        let size = unsafe { (*hs).building_flags };
        // Resolve only the native shell at the first construction trigger; the
        // entry already resolved its owner. House lifecycle callers also supplied
        // their shell. No owner reference spans any construction callback.
        let shell = self.town_shell(t);
        let town_ref = TownRef {
            shell,
            state: self.owner,
            id: t,
        };
        let stage_changed = |part: TileIndex| {
            house::trigger_house_animation_construction_stage_changed(
                self.leaves,
                self.services,
                town_ref,
                part,
            );
        };
        stage_changed(tile);
        if size.any(BuildingFlags::BUILDING_2_TILES_Y) {
            stage_changed(tile + self.map().diff(0, 1));
        }
        if size.any(BuildingFlags::BUILDING_2_TILES_X) {
            stage_changed(tile + self.map().diff(1, 0));
        }
        if size.any(BuildingFlags::BUILDING_HAS_4_TILES) {
            stage_changed(tile + self.map().diff(1, 1));
        }
    }
}
/// House selection, ticks and the town command bodies (`town_cmd.cpp`).
impl Engine<'_> {
    /// `TryBuildTownHouse`'s zone set: the town zone of the tile and its climate.
    fn town_house_zones(&self, tile: TileIndex, maxz: i32) -> HouseZones {
        // SAFETY: Live bound owner; immediate copied reads.
        let mut zones = HouseZones::from_element(unsafe {
            get_town_radius_group(self.owner, tile, self.map())
        });
        zones = zones.with(HouseZones::from_element(
            match LandscapeType::from_underlying((self.leaves.climate)()) {
                LandscapeType::Temperate => HouseZone::ClimateTemperate,
                LandscapeType::Arctic => {
                    if maxz > i32::from(crate::snow_line::highest_snow_line(self.services)) {
                        HouseZone::ClimateSubarcticAboveSnow
                    } else {
                        HouseZone::ClimateSubarcticBelowSnow
                    }
                }
                LandscapeType::Tropic => HouseZone::ClimateSubtropic,
                // LandscapeType::Toyland
                _ => HouseZone::ClimateToyland,
            },
        ));
        zones
    }
    /// `TryBuildTownHouse`'s list of all possible houses that can be built, with
    /// their total probability.
    fn collect_town_house_candidates(&self, zones: HouseZones) -> u32 {
        clear_house_candidates();
        let mut probability_max = 0_u32;
        /* Generate a list of all possible houses that can be built. */
        // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
        for index in 0..unsafe { crate::house::house_specs() }.len() {
            let house = index as HouseID;
            let hs = HouseSpec::get(house);
            // SAFETY (each load of `hs` below): The spec storage's contract (`house.rs`): the
            // loop makes no call that can reach it; field-sized loads.
            /* Verify that the candidate house spec matches the current tile status */
            // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
            if !unsafe { (*hs).building_availability }.all(zones)
                // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
                || !unsafe { (*hs).enabled }
                // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
                || unsafe { (*hs).grf_prop.override_id } != INVALID_HOUSE_ID
            {
                continue;
            }
            // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
            let class_id = unsafe { (*hs).class_id };
            /* Don't let these counters overflow. Global counters are 32bit, there will never be that many houses. */
            // SAFETY: Original valid spec/count indices; immediate read ends
            // before the next spec query or any construction callback.
            let count = unsafe {
                if class_id == HOUSE_NO_CLASS {
                    /* If the house has no class, check id_count instead */
                    (&(*self.owner).id_counts)[usize::from(house)]
                } else {
                    /* id_count is always <= class_count, so it doesn't need to be checked */
                    (&(*self.owner).class_counts)[usize::from(class_id)]
                }
            };
            if count == u16::MAX {
                continue;
            }
            // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
            let cur_prob = u32::from(unsafe { (*hs).probability });
            probability_max = probability_max.wrapping_add(cur_prob);
            add_house_candidate(house, cur_prob);
        }
        probability_max
    }
    /// `TryBuildTownHouse`: false iff no house can be built on this tile.
    fn try_build_town_house(&self, t: TownID, mut tile: TileIndex, modes: TownExpandModes) -> bool {
        /* forbidden building here by town layout */
        if !self.town_layout_allows_house_here(tile, modes) {
            return false;
        }
        /* no house allowed at all, bail out */
        if !self.can_build_house_here(tile, false) {
            return false;
        }
        let slope = self.get_tile_slope(tile);
        let maxz = self.get_tile_max_z(tile);
        /* Get the town zone type of the current tile, as well as the climate.
         * This will allow to easily compare with the specs of the new house to build */
        let zones = self.town_house_zones(tile, maxz);
        /* bits 0-4 are used
         * bits 11-15 are used
         * bits 5-10 are not used. */
        let mut probability_max = self.collect_town_house_candidates(zones);
        let base_tile = tile;
        while probability_max > 0 {
            /* Building a multitile building can change the location of tile.
             * The building would still be built partially on that tile, but
             * its northern tile would be elsewhere. However, if the callback
             * fails we would be basing further work from the changed tile.
             * So a next 1x1 tile building could be built on the wrong tile. */
            tile = base_tile;
            /* remove tested house from the set */
            let (house, probability) =
                take_house_candidate(self.services.random_range(probability_max));
            probability_max -= probability;
            let hs = HouseSpec::get(house);
            // SAFETY (each load of `hs` below): The spec storage's contract (`house.rs`):
            // `hs` stays live through the construction callback, which loads no GRF.
            // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
            let extra_flags = || unsafe { (*hs).extra_flags };
            if !crate::genworld::generating()
                && !(self.leaves.environment.editor)()
                && extra_flags().test(HouseExtraFlag::BuildingIsHistorical)
            {
                continue;
            }
            let year = crate::timer_game_common::calendar_year();
            // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
            if year < unsafe { (*hs).min_year } || year > unsafe { (*hs).max_year } {
                continue;
            }
            /* Special houses that there can be only one of. */
            // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
            let building_flags = unsafe { (*hs).building_flags };
            let mut oneof = TownFlags::EMPTY;
            if building_flags.test(BuildingFlag::IsChurch) {
                oneof.set(TownFlag::HasChurch);
            } else if building_flags.test(BuildingFlag::IsStadium) {
                oneof.set(TownFlag::HasStadium);
            }
            if self.flags().any(oneof) {
                continue;
            }
            /* Make sure there is no slope? */
            let noslope = building_flags.test(BuildingFlag::NotSloped);
            if noslope && slope != Slope::SLOPE_FLAT {
                continue;
            }
            if building_flags.test(BuildingFlag::Size2x2) {
                if !self.check_town_build_2x2_house(&mut tile, maxz, noslope, modes) {
                    continue;
                }
            } else if building_flags.test(BuildingFlag::Size2x1) {
                if !self.check_town_build_2_house(
                    &mut tile,
                    maxz,
                    noslope,
                    DiagDirection::DIAGDIR_SW,
                    modes,
                ) {
                    continue;
                }
            } else if building_flags.test(BuildingFlag::Size1x2) {
                if !self.check_town_build_2_house(
                    &mut tile,
                    maxz,
                    noslope,
                    DiagDirection::DIAGDIR_SE,
                    modes,
                ) {
                    continue;
                }
            } else {
                /* 1x1 house checks are already done */
            }
            let random_bits = self.services.random() as u8;
            // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
            if unsafe { (*hs).callback_mask }.test(HouseCallbackMask::AllowConstruction)
                // SAFETY: The spec storage's contract (`house.rs`); field-sized loads of the spec.
                && !unsafe { resolver::allow_construction(t, tile, hs, house, random_bits) }
            {
                continue;
            }
            /* Special houses that there can be only one of. */
            self.set_flags(self.flags() | oneof);
            self.build_town_house(
                t,
                BuildTownHouse {
                    tile,
                    hs,
                    house,
                    random_bits,
                    house_completed: false,
                    is_protected: extra_flags().test(HouseExtraFlag::BuildingIsProtected),
                },
            );
            return true;
        }
        false
    }
    /// `TownTickHandler`: handle the town tick for a single town, by growing the
    /// town if desired.
    fn town_tick_handler(&self, t: TownID) {
        if !self.flags().test(TownFlag::IsGrowing) {
            return;
        }
        let mut modes = TownExpandModes::from_element(TownExpandMode::Buildings);
        if unsafe { self.services.settings().allow_town_roads.read() } {
            modes = modes.with(TownExpandModes::from_element(TownExpandMode::Roads));
        }
        let mut i = i32::from(self.grow_counter()) - 1;
        if i < 0 {
            i = i32::from(if self.grow_town(t, modes) {
                self.growth_rate()
            } else {
                /* If growth failed wait a bit before retrying */
                self.growth_rate().min((TOWN_GROWTH_TICKS - 1) as u16)
            });
        }
        self.set_grow_counter(i as u16);
    }
    /// `CmdExpandTown`'s execution.
    fn expand_town(&self, t: TownID, grow_amount: u32, modes: TownExpandModes) {
        /* The more houses, the faster we grow */
        if grow_amount == 0 {
            let amount = self
                .services
                .random_range(u32::from(clamp_to_u16(i64::from(self.num_houses() / 10))))
                + 3;
            self.set_num_houses(self.num_houses().wrapping_add(amount));
            // SAFETY: Pure immediate owner mutation, without native callbacks.
            unsafe {
                update_town_radius(self.owner);
            }
            for _ in 0..amount * 10 {
                self.grow_town(t, modes);
            }
            self.set_num_houses(self.num_houses().wrapping_sub(amount));
        } else {
            for _ in 0..grow_amount {
                /* Try several times to grow, as we are really suppose to grow */
                for _ in 0..25 {
                    if self.grow_town(t, modes) {
                        break;
                    }
                }
            }
        }
        // SAFETY: Pure immediate owner mutation, without native callbacks.
        unsafe {
            update_town_radius(self.owner);
        }
        policy::update_town_max_pass(self.leaves, self.owner);
    }
    /// `OnTick_Town`: iterate through all towns and call their tick handler.
    fn on_tick_town(mut self) {
        if (self.leaves.environment.editor)() {
            return;
        }
        for id in iterate(|from| self.leaves.next_town(from)) {
            // Each town starts with an empty map and shell cache.
            self.map.take();
            self.house_shell.take();
            self.owner = (self.services.town_owner_by_id)(u32::from(id.base()));
            self.town_tick_handler(id);
        }
    }
    /// `CmdTownGrowthRate`'s execution.
    fn town_growth_rate(&self, t: TownID, growth_rate: u16) {
        if growth_rate == 0 {
            /* Just clear the flag, UpdateTownGrowth will determine a proper growth rate */
            self.flags_reset(TownFlag::CustomGrowth);
        } else {
            let old_rate = u32::from(self.growth_rate());
            let grow_counter = u32::from(self.grow_counter());
            self.set_grow_counter(if grow_counter >= old_rate {
                /* This also catches old_rate == 0 */
                growth_rate
            } else {
                /* Scale grow_counter, so half finished houses stay half finished */
                (grow_counter * u32::from(growth_rate) / old_rate) as u16
            });
            self.set_growth_rate(growth_rate);
            self.flags_set(TownFlag::CustomGrowth);
        }
        self.update_town_growth(t);
    }
    /// `TownActionFundBuildings`'s execution.
    fn town_action_fund_buildings(&self, t: TownID) {
        /* And grow for 3 months */
        self.set_fund_buildings_months(3);
        /* Enable growth (also checking GameScript's opinion) */
        self.update_town_growth(t);
        /* Build a new house, but add a small delay to make sure
         * that spamming funding doesn't let town grow any faster
         * than 1 house per 2 * TOWN_GROWTH_TICKS ticks.
         * Also emulate original behaviour when town was only growing in
         * TOWN_GROWTH_TICKS intervals, to make sure that it's not too
         * tick-perfect and gives player some time window where they can
         * spam funding with the exact same efficiency.
         */
        let grow_counter = i32::from(self.grow_counter());
        let growth_rate = i32::from(self.growth_rate());
        let ticks = TOWN_GROWTH_TICKS;
        self.set_grow_counter(
            (grow_counter.min(2 * ticks - (growth_rate - grow_counter) % ticks)) as u16,
        );
    }
}
pub(crate) unsafe fn tick_all(
    leaves: *const Leaves,
    services: *const Services,
    road: *const crate::road_cmd::CommandContext,
) {
    let mut engine = engine(leaves, services);
    engine.road = road;
    engine.on_tick_town();
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_road_type(
    leaves: *const Leaves,
    services: *const Services,
) -> u32 {
    u32::from(unsafe { get_town_road_type(leaves, services) }.to_underlying())
}
/// `GetTownRoadType`: the direct Rust entry.
/// # Safety
/// Both tables are the live process-lifetime town tables.
pub(crate) unsafe fn get_town_road_type(
    leaves: *const Leaves,
    services: *const Services,
) -> RoadType {
    engine(leaves, services).get_town_road_type()
}
/// The `SumHistory` specialisation for `Town::SuppliedHistory`.
impl crate::history::HistoryElement for SuppliedHistory {
    // Original std::accumulate's literal 0 deduces an int accumulator. Each lambda
    // result narrows to int, then the final int sign-extends to the uint64 destination.
    fn sum_history(history: &[Self]) -> Self {
        let production = history.iter().fold(0_i32, |sum, h| {
            (sum as u64).wrapping_add(u64::from(h.production)) as i32
        }) as u64;
        let transported = history.iter().fold(0_i32, |sum, h| {
            (sum as u64).wrapping_add(u64::from(h.transported)) as i32
        }) as u64;
        SuppliedHistory {
            production: clamp_to_u32(production / history.len() as u64),
            transported: clamp_to_u32(transported / history.len() as u64),
        }
    }
}
/// The monthly town loop (`town_cmd.cpp`'s economy monthly timer).
impl Engine<'_> {
    /// The monthly timer's counters and statistics for one town.
    fn monthly_statistics(&self, month: u8) {
        // SAFETY: No callback or service spans this borrow of canonical histories.
        let state = unsafe { &mut *self.owner };
        /* Check for active town actions and decrement their counters. */
        if state.growth.road != 0 {
            state.growth.road -= 1;
        }
        if state.growth.funding != 0 {
            state.growth.funding -= 1;
        }
        if state.simulation.exclusive_counter != 0 {
            state.simulation.exclusive_counter -= 1;
            if state.simulation.exclusive_counter == 0 {
                state.simulation.exclusivity = CompanyID::Invalid.base();
            }
        }
        /* Check for active failed bribe cooloff periods and decrement them. */
        // Company traversal reads the pool, so this borrow ends before it.
        for c in crate::company_base::iterate(self.services, 0) {
            let company = crate::company::CompanyRef(c).index();
            // SAFETY: Live canonical owner; no reference spans the next pool step.
            unsafe {
                let unwanted = &mut (*self.owner).simulation.unwanted[usize::from(company.base())];
                if *unwanted != 0 {
                    *unwanted -= 1;
                }
            }
        }
        // SAFETY: Reacquire only after traversal; no callback spans history writes.
        let state = unsafe { &mut *self.owner };
        state.simulation.valid_history = crate::history::update_valid_history(
            state.simulation.valid_history,
            &crate::history_type::HISTORY_YEAR,
            u32::from(month),
        );
        /* Update cargo statistics. */
        for supplied in &mut state.supplied {
            crate::history::rotate_history(
                &mut supplied.history,
                state.simulation.valid_history,
                &crate::history_type::HISTORY_YEAR,
                u32::from(month),
            );
        }
        for received in &mut state.simulation.received {
            received.old_max = received.new_max;
            received.new_max = 0;
            received.old_act = received.new_act;
            received.new_act = 0;
        }
    }
    /// `UpdateTownRating`: monthly update of town and station ratings.
    fn update_town_rating(&self, t: TownID) {
        /* Increase company ratings if they're low */
        for c in crate::company_base::iterate(self.services, 0) {
            let company = crate::company::CompanyRef(c).index();
            // SAFETY: Immediate field update; borrow ends before the next pool step.
            unsafe {
                let rating = &mut (*self.owner).simulation.ratings[usize::from(company.base())];
                if i32::from(*rating) < RATING_GROWTH_MAXIMUM {
                    *rating = RATING_GROWTH_MAXIMUM.min(i32::from(*rating) + RATING_GROWTH_UP_STEP)
                        as i16;
                }
            }
        }
        self.for_all_stations_near_town(|c, st| {
            let activity = unsafe { crate::station_service::activity((c.owner)(st)) };
            let active = activity.time_since_load <= 20 || activity.time_since_unload <= 20;
            let commands = unsafe { &*(self.services.station_commands)() };
            let world = unsafe { &*commands.station };
            let owner = (world.station_owner)(st);
            if !crate::company_base::is_valid_id(
                self.services,
                crate::company_type::CompanyID::from_base(owner),
            ) {
                return;
            }
            unsafe {
                let rating = &mut (*self.owner).simulation.ratings[usize::from(owner)];
                *rating = if active {
                    let new_rating = i32::from(*rating) + RATING_STATION_UP_STEP;
                    new_rating.min(i32::from(i16::MAX)) as i16 // do not let it overflow
                } else {
                    let new_rating = i32::from(*rating) + RATING_STATION_DOWN_STEP;
                    new_rating.max(i32::from(i16::MIN)) as i16
                };
            }
        });
        /* clamp all ratings to valid values */
        // SAFETY: All station visitors returned; no callback spans clamping.
        unsafe {
            for rating in &mut (*self.owner).simulation.ratings {
                *rating =
                    crate::math::clamp(i32::from(*rating), RATING_MINIMUM, RATING_MAXIMUM) as i16;
            }
        }
        (self.leaves.dirty_authority)(u32::from(t.base()));
    }
}
/// `_economy_towns_monthly`: each town's monthly statistics, growth and rating.
pub(crate) unsafe fn economy_towns_monthly(
    leaves: *const Leaves,
    services: *const Services,
    month: u8,
) {
    let engine = engine(leaves, services);
    for t in iterate(|from| engine.leaves.next_town(from)) {
        let owner = engine.clone().bind(t);
        owner.monthly_statistics(month);
        owner.update_town_growth(t);
        owner.update_town_rating(t);
        (owner.leaves.dirty_town)(u32::from(t.base()));
    }
}
/// Native fixture observes the real station-count and monthly-rating consumers.
#[cfg(feature = "native-test-support")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_test_town_stations(
    leaves: *const Leaves,
    services: *const Services,
    town: u32,
) -> u32 {
    let t = TownID::from_base(town as u16);
    let e = engine(leaves, services).bind(t);
    let count = e.count_active_stations();
    e.update_town_rating(t);
    count
}
/// `_town_rating_test` and `_town_test_ratings`; the town rating is in test-mode
/// while `depth` is not zero.
#[derive(Default)]
struct RatingTest {
    /// Number of times test-mode is switched on.
    depth: i32,
    /// Map of towns to modified ratings, while in town rating test-mode.
    ratings: std::collections::BTreeMap<usize, i32>,
}
static RATING_TEST: GameState<RatingTest> = GameState::new(RatingTest {
    depth: 0,
    ratings: std::collections::BTreeMap::new(),
});
/// `SetTownRatingTestMode`: switch the town rating to test-mode, to allow commands
/// to be tested without affecting current ratings. The function is safe to use
/// in nested calls.
pub(crate) fn set_town_rating_test_mode(shared: &Services, mode: bool) {
    // SAFETY: Game-state-mutex serialized scratch; no callback.
    let test = unsafe { &mut *RATING_TEST.get() };
    if mode {
        if test.depth == 0 {
            test.ratings.clear();
        }
        test.depth = test.depth.wrapping_add(1);
    } else {
        // assert(ref_count > 0); the assertion policy is read only when it fails.
        if test.depth <= 0 {
            let world = crate::map_func::World::new(shared);
            native_assert!(world.assertions() => test.depth > 0);
        }
        test.depth = test.depth.wrapping_sub(1);
    }
}
/// # Safety
/// `shared` is the live shared services table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_rating_test(shared: *const Services, mode: bool) {
    set_town_rating_test_mode(unsafe { &*shared }, mode);
}
/// `GetRating`: the rating of a town for the current company. `shell` keys the
/// test-mode ratings, as the original's `Town *` does.
/// # Safety
/// `state` is the live owner of `shell` and `company` is valid.
pub(crate) unsafe fn get_rating(
    state: *const State,
    shell: *const crate::town_type::TownHandle,
    company: CompanyID,
) -> i32 {
    // SAFETY: Serialized immediate accesses; native shell address preserves source map keys and reuse.
    let test = unsafe { &*RATING_TEST.get() };
    if test.depth != 0 {
        if let Some(rating) = test.ratings.get(&(shell as usize)) {
            return *rating;
        }
    }
    // SAFETY: Original source invokes this only with live owner and valid company.
    unsafe { i32::from((*state).simulation.ratings[usize::from(company.base())]) }
}
/// The town of a `ChangeTownRating` call: its owner (null for no town), its index and
/// the shell address that keys the test-mode ratings.
#[derive(Clone, Copy)]
pub(crate) struct RatedTown {
    pub state: *mut State,
    pub id: TownID,
    pub shell: *const crate::town_type::TownHandle,
}
/// The arguments of one `ChangeTownRating` call; `company` is `_current_company` and
/// `bulldozer` the magic bulldozer cheat, both observed by the caller.
#[derive(Clone, Copy)]
pub(crate) struct RatingChange {
    pub company: CompanyID,
    pub add: i32,
    pub maximum: i32,
    pub flags: DoCommandFlags,
    pub bulldozer: bool,
}
/// `ChangeTownRating`: change the town rating of `change.company` by `change.add`,
/// without passing `change.maximum`.
/// # Safety
/// `t.state` is null or a live owner; the tables are live for the call.
pub(crate) unsafe fn change_town_rating(
    leaves: &Leaves,
    services: &Services,
    t: RatedTown,
    change: RatingChange,
) {
    let RatingChange {
        company,
        add,
        maximum,
        flags,
        bulldozer,
    } = change;
    let (state, shell) = (t.state, t.shell as usize);
    /* if magic_bulldozer cheat is active, town doesn't penalize for removing stuff */
    if state.is_null()
        || flags.test(DoCommandFlag::NoModifyTownRating)
        || !crate::company_base::is_valid_id(services, company)
        || (bulldozer && add < 0)
    {
        return;
    }
    // SAFETY: Valid company, immediate read through original scratch precedence.
    let mut rating = unsafe { get_rating(state, t.shell, company) };
    if add < 0 {
        if rating > maximum {
            rating = rating.wrapping_add(add).max(maximum);
        }
    } else if rating < maximum {
        rating = rating.wrapping_add(add).min(maximum);
    }
    let testing = {
        // SAFETY: No callback during scratch map insertion.
        let test = unsafe { &mut *RATING_TEST.get() };
        if test.depth == 0 {
            false
        } else {
            test.ratings.insert(shell, rating);
            true
        }
    };
    if !testing {
        // SAFETY: Field writes finish before native window invalidation.
        unsafe {
            let mut have_ratings = CompanyMask::from_base((*state).simulation.have_ratings);
            have_ratings.set(company);
            (*state).simulation.have_ratings = have_ratings.base();
            (*state).simulation.ratings[usize::from(company.base())] = rating as i16;
        }
        (leaves.dirty_authority)(u32::from(t.id.base()));
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_change_rating(
    leaves: *const Leaves,
    services: *const Services,
    state: *mut State,
    town: u32,
    shell: usize,
    company: u8,
    add: i32,
    maximum: i32,
    flags: u16,
) {
    let flags = DoCommandFlags::from_base(flags);
    unsafe {
        change_town_rating(
            &*leaves,
            &*services,
            RatedTown {
                state,
                id: TownID::from_base(town as u16),
                shell: shell as *const crate::town_type::TownHandle,
            },
            RatingChange {
                company: CompanyID::from_base(company),
                add,
                maximum,
                flags,
                bulldozer: crate::cheat::magic_bulldozer(),
            },
        );
    }
}

/// `Town::GetPercentTransported`: the last-month transported percentage of a cargo.
///
/// # Safety
/// Serialized live owner; no callback or owner borrow survives this call.
pub(crate) unsafe fn get_percent_transported(state: *const State, cargo_type: CargoType) -> u8 {
    if !is_valid_cargo_type(cargo_type) {
        return 0;
    }
    let rows = unsafe { &(*state).supplied };
    let at = unsafe { find_supplied(state, cargo_type) };
    if at == rows.len() {
        return 0;
    }
    rows[at].history[usize::from(LAST_MONTH)].percent_transported()
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDTownSuppliedEntry" ["probe"] => SuppliedEntry {
        entry,
        created,
    };
    "OpenTTDTownAuthorityServices" ["probe"] => AuthorityServices { town_index };
    "OpenTTDTownRef" ["probe"] => TownRef {
        shell,
        state,
        id,
    };
    "OpenTTDTownSimulationFields" ["probe"] => SimulationFields {
        valid_history,
        xy,
        num_houses,
        population,
        radius,
        goal,
        ratings,
        received,
        noise_reached,
        time_until_rebuild,
        statues,
        have_ratings,
        unwanted,
        exclusivity,
        exclusive_counter,
        larger_town,
        layout,
        townnamegrfid,
        townnametype,
        townnameparts,
    };
    "OpenTTDTownReceived" ["probe"] => Received {
        old_max,
        new_max,
        old_act,
        new_act,
    };
    "OpenTTDTownSuppliedHistory" ["probe"] => SuppliedHistory {
        production,
        transported,
    };
    "OpenTTDTownSupplied" ["probe"] => Supplied {
        cargo,
        history,
    };
    "OpenTTDTownRoadChoice" ["probe"] => RoadChoice {
        introduction_date,
        max_speed,
        town_build,
    };
    "OpenTTDTownStationActivity" ["probe"] => StationActivity {
        time_since_load,
        time_since_unload,
    };
    "OpenTTDTownGrowthFields" ["probe"] => GrowthFields {
        counter,
        rate,
        funding,
        road,
        flags,
    };
    "OpenTTDTownSlots" ["probe"] => Slots {
        data,
        size,
    };

    "OpenTTDTownLeaves" ["probe"] => crate::town::Leaves {
        shared,
        map_log_x,

        environment,
        climate,

        road_info,
        dirty_authority,
        dirty_town,
        terraform_price,
        set_road_town,
        exchange_company,
        make_house,

        update_virt,
        build_bridge,
        build_tunnel,
        houses,
    };
}

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
mod policy_tests;

#[cfg(test)]
mod tunnel_tests;

#[cfg(test)]
mod protocol_tests;
