/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Complete town growth policy; canonical map, pools and shared caches remain C++.
//! Commands and `NewGRF` callbacks run directly after all owner access ends.
//! No private-state reference survives a shared service or reentry.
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
use crate::bitmath_func::gb;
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
    BuildingFlag, BuildingFlags, HOUSE_NO_CLASS, HouseExtraFlag, HouseExtraFlags, HouseZone,
    HouseZones, INVALID_HOUSE_ID, NUM_HOUSE_ZONES, NUM_HOUSES, TOWN_HOUSE_COMPLETED,
};
use crate::house_type::{HouseClassID, HouseID};
use crate::landscape_type::LandscapeType;
use crate::map_func::Map;
use crate::map_type::TileIndexDiffC;
use crate::math::{clamp_to_u8, clamp_to_u16, clamp_to_u32, round_div_su};
use crate::newgrf_callbacks::{HouseCallbackMask, HouseCallbackMasks};
use crate::random_func::chance16;
use crate::road::RoadTypeFlag;
use crate::road_func::diag_dir_to_road_bits;
use crate::road_type::{DisallowedRoadDirections, RoadBits, RoadTramType, RoadType};
use crate::services::Services;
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
pub struct TownFlag(pub u8);
crate::enum_type::impl_underlying!(TownFlag, u8);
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
pub struct TownFlags(pub u8);
crate::strong_typedef_type::impl_base!(TownFlags, u8);
impl TownFlags {
    /// Empty native bit set.
    pub const EMPTY: Self = Self(0);
    /// Native element-to-set conversion.
    #[must_use]
    pub const fn from_element(element: TownFlag) -> Self {
        Self(1 << element.0)
    }
    /// Native `Test` of one element.
    #[must_use]
    pub const fn test(self, element: TownFlag) -> bool {
        self.0 & Self::from_element(element).0 != 0
    }
    /// Native `Reset` of one element.
    pub fn reset(&mut self, element: TownFlag) {
        self.0 &= !Self::from_element(element).0;
    }
    /// Native `Set` of one element.
    pub fn set(&mut self, element: TownFlag) {
        self.0 |= Self::from_element(element).0;
    }
    /// Native `Any` of a set.
    #[must_use]
    pub const fn any(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}
crate::base_bitset_type::impl_bitset_ops!(TownFlags);

/// Settings for town council attitudes (`town.h`), retaining every underlying byte.
/// Rating tables index by the attitude's value; the lenient, tolerant and hostile
/// values join with their first named Rust user.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TownCouncilAttitudes(pub u8);
crate::enum_type::impl_underlying!(TownCouncilAttitudes, u8);
impl TownCouncilAttitudes {
    /// Permissive (local authority disabled).
    pub const TOWN_COUNCIL_PERMISSIVE: Self = Self(3);
}

/// Action types that a company must ask permission for to a town authority (`town.h`).
/// Native callers pass the element; Rust indexes the needed-rating table by it.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TownRatingCheckType(pub u8);
crate::enum_type::impl_underlying!(TownRatingCheckType, u8);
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
pub struct TownAction(pub u8);
crate::enum_type::impl_underlying!(TownAction, u8);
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
pub struct TownActions(pub u8);
crate::strong_typedef_type::impl_base!(TownActions, u8);
impl TownActions {
    /// Empty native bit set.
    pub const EMPTY: Self = Self(0);
    /// Native `Set` of one element.
    pub fn set(&mut self, element: TownAction) {
        self.0 |= 1 << element.0;
    }
    /// Native `Test` of one element.
    #[must_use]
    pub const fn test(self, element: TownAction) -> bool {
        self.0 & (1 << element.0) != 0
    }
}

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
            xy: TileIndex::INVALID.base(),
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
            exclusivity: CompanyID::INVALID.base(),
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
/// SAFETY: Live serialized town owner and original cargo acceptance effect.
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
/// SAFETY: Live serialized canonical owner; the returned value is a copy.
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
/// SAFETY: The caller supplies a live owner; this immediate copied read retains no borrow.
pub(crate) unsafe fn position(state: *const State) -> TileIndex {
    // SAFETY: Caller establishes owner lifetime and serialized access.
    TileIndex::from_base(unsafe { (*state).simulation.xy })
}
/// Read only `Town::cache.squared_town_zone_radius[zone]` at the original observation point.
/// SAFETY: The caller supplies a live owner; this immediate copied read retains no borrow.
pub(crate) unsafe fn squared_town_zone_radius(state: *const State, zone: HouseZone) -> u32 {
    // SAFETY: Caller establishes owner lifetime and serialized access.
    unsafe { (*state).simulation.radius[usize::from(zone.to_underlying())] }
}
/// Read only the canonical population at the original observation point.
/// SAFETY: The caller supplies a live owner; this immediate copied read retains no borrow.
pub(crate) unsafe fn population(state: *const State) -> u32 {
    // SAFETY: Caller establishes owner lifetime and serialized access.
    unsafe { (*state).simulation.population }
}
/// Read only the canonical house count at the original observation point.
/// SAFETY: The caller supplies a live owner; this immediate copied read retains no borrow.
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
pub struct TownDirectoryInvalidateWindowData(pub i32);
crate::enum_type::impl_underlying!(TownDirectoryInvalidateWindowData, i32);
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
/// `Town::Iterate()`: the valid towns in pool order from `TownID::BEGIN`. `next(from)`
/// is the pool's next valid index at or after `from`, or `u32::MAX` past the end; it is
/// called only when the iteration advances, after the previous town's visit.
pub(crate) fn iterate(mut next: impl FnMut(u32) -> u32) -> impl Iterator<Item = TownID> {
    let mut from = Some(u32::from(TownID::BEGIN.base()));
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
    let mut from = Some(u32::from(TownID::BEGIN.base()));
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
/// SAFETY: Live serialized owner; no callback or mutation during the read.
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
        .unwrap();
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
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HouseAvailability {
    pub zones: u16,
    pub override_id: u16,
    pub class_id: u16,
    pub probability: u8,
    pub enabled: bool,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HousePlacement {
    pub min_year: i32,
    pub max_year: i32,
}
/// Narrow authority settings are read only at their source short-circuit points.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AuthorityServices {
    pub bulldozer: extern "C" fn() -> bool,
    pub town_index: extern "C" fn(*const crate::town_type::TownHandle) -> u16,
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
    if !(s.company_valid)(company) || flags.test(DoCommandFlag::NoTestTownRating) {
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
            u64::from((a.town_index)(town)),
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
    if !(s.company_valid)(company) || (a.bulldozer)() || flags.test(DoCommandFlag::NoTestTownRating)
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
            u64::from((a.town_index)(town)),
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
    pub house_availability: extern "C" fn(u16) -> HouseAvailability,
    pub house_placement: extern "C" fn(u16) -> HousePlacement,
    pub house_population: extern "C" fn(u16) -> u8,
    pub house_flags: extern "C" fn(u16) -> u8,
    pub house_extra_flags: extern "C" fn(u16) -> u8,
    pub house_callbacks: extern "C" fn(u16) -> u16,
    pub road_info: extern "C" fn(u8) -> RoadChoice,
    pub dirty_authority: extern "C" fn(u32),
    pub dirty_town: extern "C" fn(u32),
    pub terraform_price: extern "C" fn() -> i64,
    pub set_road_town: extern "C" fn(u32, u32),
    pub exchange_company: extern "C" fn(u32) -> u32,
    pub house_class: extern "C" fn(u16) -> u16,
    pub make_house: extern "C" fn(u32, u32, u32, u32),

    /// `Town::UpdateVirtCoord`: resize the sign (label) of the town after it changes.
    pub update_virt: extern "C" fn(*mut crate::town_type::TownHandle),
    pub house_count: extern "C" fn() -> u32,
    pub build_bridge: extern "C" fn(u32, u32, u32, u32, u32) -> bool,
    pub build_tunnel: extern "C" fn(u32, u32, u32) -> bool,
    pub assert_clear_house: extern "C" fn(bool),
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
    /// The native assertion handler for the shared header preconditions.
    fn check(&self) -> impl Fn(bool) + Copy + '_ {
        |ok| crate::movement::native_assert(self.services, ok)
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
                    cost: out.money(),
                    success: out.ok(),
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
                        if world.asserted(|m| crate::tile_map::get_tropic_zone(m, self.xy()))
                            == TropicZone::TROPICZONE_DESERT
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
            self.map().tile_offs_by_diag_dir(
                change_diag_dir(dir, DiagDirDiff::DIAGDIRDIFF_90RIGHT, self.check()),
                self.check(),
            ),
            self.map().tile_offs_by_diag_dir(
                change_diag_dir(dir, DiagDirDiff::DIAGDIRDIFF_90LEFT, self.check()),
                self.check(),
            ),
            self.map()
                .tile_offs_by_diag_dir(reverse_diag_dir(dir, self.check()), self.check()),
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
                && self.get_town_road_bits(self.map().tile_add(tile, cur, self.check()))
                    & diag_dir_to_road_bits(
                        if pos & 2 != 0 {
                            dir
                        } else {
                            reverse_diag_dir(dir, self.check())
                        },
                        self.check(),
                    )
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
        if world.is_bridge_above(tile)
            && world.get_bridge_axis(tile) == diag_dir_to_axis(dir, self.check())
        {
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
        let cur_slope = if (self.services.build_on_slopes)() {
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
        if desired_slope != cur_slope && complement_slope(desired_slope, self.check()) != cur_slope
        {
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
        crate::map_func::World::new(self.services)
            .assert_with(|| tile.base() < self.services.map_size());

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
        world.assert_with(|| tile.base() < self.services.map_size());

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
        if diag_dir_to_road_bits(reverse_diag_dir(dir, self.check()), self.check()) & rb_template
            != RoadBits::ROAD_NONE
        {
            return rb_template;
        }
        /* If not generate a straight road in the direction of the growth */
        diag_dir_to_road_bits(dir, self.check())
            | diag_dir_to_road_bits(reverse_diag_dir(dir, self.check()), self.check())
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
        for dir in
            DiagDirection::DIAGDIR_BEGIN.to_underlying()..DiagDirection::DIAGDIR_END.to_underlying()
        {
            /* Count both void and house tiles for checking whether there
             * are enough houses in the area. This to make it likely that
             * houses get build up to the edge of the map. */
            if matches!(
                world.kind(self.map().tile_add_by_diag_dir(
                    tile,
                    DiagDirection::from_underlying(dir),
                    self.check()
                )),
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
        let delta = self.map().tile_offs_by_diag_dir(road_dir, self.check()); // +1 tile in the direction of the road
        let next_tile = TileIndex::from_base(tile.base().wrapping_add_signed(delta)); // The tile beyond which must be connectable to the target tile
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
                        == diag_dir_to_axis(road_dir, self.check());
                }
                if world.is_bay_road_stop_tile(next_tile) {
                    return world.get_bay_road_stop_dir(next_tile)
                        == reverse_diag_dir(road_dir, self.check());
                }
                return false;
            }
            /* If the next tile is a road depot, allow if it's facing the right way. */
            TileType::MP_ROAD => {
                return world.is_road_depot(next_tile)
                    && world.get_road_depot_direction(next_tile)
                        == reverse_diag_dir(road_dir, self.check());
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
        let rcmd = diag_dir_to_road_bits(reverse_diag_dir(road_dir, self.check()), self.check());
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
        if self.get_town_road_bits(self.map().tile_add_by_diag_dir(
            tile,
            reverse_diag_dir(bridge_dir, self.check()),
            self.check(),
        )) & diag_dir_to_road_bits(bridge_dir, self.check())
            == RoadBits::ROAD_NONE
        {
            return false;
        }
        /* We are in the right direction */
        let mut bridge_length = 0_u32; // This value stores the length of the possible bridge
        let mut bridge_tile = tile; // Used to store the other waterside

        let delta = self.map().tile_offs_by_diag_dir(bridge_dir, self.check());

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
                        & inclined_slope(reverse_diag_dir(bridge_dir, self.check()), || {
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
        if self.get_town_road_bits(self.map().tile_add_by_diag_dir(
            tile,
            reverse_diag_dir(tunnel_dir, self.check()),
            self.check(),
        )) & diag_dir_to_road_bits(tunnel_dir, self.check())
            == RoadBits::ROAD_NONE
        {
            return false;
        }
        let delta = self.map().tile_offs_by_diag_dir(tunnel_dir, self.check());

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
        let target_tile = tile + self.map().tile_offs_by_diag_dir(dir, self.check());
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
            let back_rb = diag_dir_to_road_bits(reverse_diag_dir(dir, self.check()), self.check());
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

        world.assert_with(|| tile.base() < self.services.map_size());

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
            if !(self.services.build_on_slopes)() || chance16(self.services, 1, 6) {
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
                    let source_dir = reverse_diag_dir(target_dir, self.check());
                    if chance16(self.services, 1, 4) {
                        /* Randomize a new target dir */
                        target_dir = self.random_diag_dir();
                        while target_dir == source_dir {
                            target_dir = self.random_diag_dir();
                        }
                    }
                    let next_tile = self
                        .map()
                        .tile_add_by_diag_dir(tile, target_dir, self.check());
                    if !self.is_road_allowed_here(t1, next_tile, target_dir) {
                        /* A road is not allowed to continue the randomized road,
                         *  return if the road we're trying to build is curved. */
                        if target_dir != reverse_diag_dir(source_dir, self.check()) {
                            return TownGrowthResult::SearchStopped;
                        }
                        /* Return if neither side of the new road is a house */
                        let right = change_diag_dir(
                            target_dir,
                            DiagDirDiff::DIAGDIRDIFF_90RIGHT,
                            self.check(),
                        );
                        let left = change_diag_dir(
                            target_dir,
                            DiagDirDiff::DIAGDIRDIFF_90LEFT,
                            self.check(),
                        );
                        if !world.is_tile_type(
                            self.map().tile_add_by_diag_dir(tile, right, self.check()),
                            TileType::MP_HOUSE,
                        ) && !world.is_tile_type(
                            self.map().tile_add_by_diag_dir(tile, left, self.check()),
                            TileType::MP_HOUSE,
                        ) {
                            return TownGrowthResult::SearchStopped;
                        }
                        /* That means that the road is only allowed if there is a house
                         *  at any side of the new road. */
                    }
                    rcmd = diag_dir_to_road_bits(target_dir, self.check())
                        | diag_dir_to_road_bits(source_dir, self.check());
                }
                _ => crate::services_assert::not_reached(),
            }
        } else if target_dir.to_underlying() < DiagDirection::DIAGDIR_END.to_underlying()
            && cur_rb
                & diag_dir_to_road_bits(reverse_diag_dir(target_dir, self.check()), self.check())
                == RoadBits::ROAD_NONE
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
                    rcmd = diag_dir_to_road_bits(
                        reverse_diag_dir(target_dir, self.check()),
                        self.check(),
                    );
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
            let target_rb = diag_dir_to_road_bits(target_dir, self.check());
            // position of a possible house
            let house_tile = if cur_rb & target_rb == RoadBits::ROAD_NONE {
                self.map()
                    .tile_add_by_diag_dir(tile, target_dir, self.check())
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
                                self.map().tile_add_by_diag_dir(
                                    house_tile,
                                    target_dir,
                                    self.check(),
                                ),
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
                                self.map().tile_add_by_diag_dir(
                                    house_tile,
                                    target_dir,
                                    self.check(),
                                ),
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
            RoadBits::ROAD_N => Some(self.map().tile_add_by_dir(
                tile,
                Direction::DIR_S,
                self.check(),
            )),
            RoadBits::ROAD_S => Some(self.map().tile_add_by_dir(
                tile,
                Direction::DIR_N,
                self.check(),
            )),
            RoadBits::ROAD_E => Some(self.map().tile_add_by_dir(
                tile,
                Direction::DIR_W,
                self.check(),
            )),
            RoadBits::ROAD_W => Some(self.map().tile_add_by_dir(
                tile,
                Direction::DIR_E,
                self.check(),
            )),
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

        world.assert_with(|| tile.base() < self.services.map_size());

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
                cur_rb &= !diag_dir_to_road_bits(
                    reverse_diag_dir(target_dir, self.check()),
                    self.check(),
                );
            }
            if cur_rb == RoadBits::ROAD_NONE {
                return false;
            }
            if world.is_tile_type(tile, TileType::MP_TUNNELBRIDGE) {
                /* Only build in the direction away from the tunnel or bridge. */
                target_dir =
                    reverse_diag_dir(world.get_tunnel_bridge_direction(tile), self.check());
            } else {
                /* Select a random bit from the blockmask, walk a step
                 * and continue the search from there. */
                loop {
                    if cur_rb == RoadBits::ROAD_NONE {
                        return false;
                    }
                    let target_bits = loop {
                        target_dir = self.random_diag_dir();
                        let target_bits = diag_dir_to_road_bits(target_dir, self.check());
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
            tile = self
                .map()
                .tile_add_by_diag_dir(tile, target_dir, self.check());
            if world.is_tile_type(tile, TileType::MP_ROAD)
                && !world.is_road_depot(tile)
                && world.has_tile_road_type(tile, RoadTramType::RTT_ROAD)
            {
                /* Don't allow building over roads of other cities */
                if world.is_road_owner(tile, RoadTramType::RTT_ROAD, Owner::TOWN)
                    && TownID::from_base((self.services.town_index)(tile.base())) != t
                {
                    return false;
                } else if world.is_road_owner(tile, RoadTramType::RTT_ROAD, Owner::NONE)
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
            Owner::TOWN.base(),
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
        for d in
            DiagDirection::DIAGDIR_SE.to_underlying()..DiagDirection::DIAGDIR_END.to_underlying()
        {
            tile += self
                .map()
                .tile_offs_by_diag_dir(DiagDirection::from_underlying(d), self.check());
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
        let mut tile2 = *tile + self.map().tile_offs_by_diag_dir(second, self.check());
        if self.town_layout_allows_house_here(tile2, modes)
            && self.check_build_house_same_z(tile2, maxz, noslope)
        {
            return true;
        }
        tile2 = *tile
            + self
                .map()
                .tile_offs_by_diag_dir(reverse_diag_dir(second, self.check()), self.check());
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
        for d in
            DiagDirection::DIAGDIR_SE.to_underlying()..=DiagDirection::DIAGDIR_END.to_underlying()
        {
            if self.town_layout_allows_2x2_house_here(tile2, modes)
                && self.check_free_2x2_area(tile2, maxz, noslope)
            {
                *tile = tile2;
                return true;
            }
            if d == DiagDirection::DIAGDIR_END.to_underlying() {
                break;
            }
            tile2 += self.map().tile_offs_by_diag_dir(
                reverse_diag_dir(DiagDirection::from_underlying(d), self.check()),
                self.check(),
            ); // go clockwise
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
        (self.leaves.assert_clear_house)(
            self.cmd_landscape_clear(DC_EXECUTE_AUTO_NO_WATER, tile)
                .success,
        );
        let class = (self.leaves.house_class)(house);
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
        if house::building_flags(self.leaves, house).test(BuildingFlag::IsAnimated) {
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
        let size = house::building_flags(self.leaves, house);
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
    /// `BuildTownHouse`: build a house at this tile.
    fn build_town_house(
        &self,
        t: TownID,
        tile: TileIndex,
        house: HouseID,
        random_bits: u8,
        house_completed: bool,
        is_protected: bool,
    ) {
        /* build the house */
        self.set_num_houses(self.num_houses().wrapping_add(1));
        let mut construction_counter = 0;
        let mut construction_stage = 0;
        if crate::genworld::generating() || (self.leaves.environment.editor)() || house_completed {
            let construction_random = self.services.random();
            construction_stage = TOWN_HOUSE_COMPLETED;
            if crate::genworld::generating()
                && !HouseExtraFlags::from_base((self.leaves.house_extra_flags)(house))
                    .test(HouseExtraFlag::BuildingIsHistorical)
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
                        i32::from((self.leaves.house_population)(house)),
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
        let size = house::building_flags(self.leaves, house);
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
        for index in 0..(self.leaves.house_count)() {
            let house = index as HouseID;
            let hs = (self.leaves.house_availability)(house);
            /* Verify that the candidate house spec matches the current tile status */
            if !HouseZones::from_base(hs.zones).all(zones)
                || !hs.enabled
                || hs.override_id != INVALID_HOUSE_ID
            {
                continue;
            }
            /* Don't let these counters overflow. Global counters are 32bit, there will never be that many houses. */
            // SAFETY: Original valid spec/count indices; immediate read ends
            // before the next spec query or any construction callback.
            let count = unsafe {
                if hs.class_id == HOUSE_NO_CLASS {
                    /* If the house has no class, check id_count instead */
                    (&(*self.owner).id_counts)[usize::from(house)]
                } else {
                    /* id_count is always <= class_count, so it doesn't need to be checked */
                    (&(*self.owner).class_counts)[usize::from(hs.class_id)]
                }
            };
            if count == u16::MAX {
                continue;
            }
            let cur_prob = u32::from(hs.probability);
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
            let hs = (self.leaves.house_placement)(house);
            let extra_flags = || HouseExtraFlags::from_base((self.leaves.house_extra_flags)(house));
            if !crate::genworld::generating()
                && !(self.leaves.environment.editor)()
                && extra_flags().test(HouseExtraFlag::BuildingIsHistorical)
            {
                continue;
            }
            let year = crate::timer_game_common::calendar_year().base();
            if year < hs.min_year || year > hs.max_year {
                continue;
            }
            /* Special houses that there can be only one of. */
            let building_flags = house::building_flags(self.leaves, house);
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
            if HouseCallbackMasks::from_base((self.leaves.house_callbacks)(house))
                .test(HouseCallbackMask::AllowConstruction)
                && !unsafe {
                    resolver::allow_construction(self.leaves, t, tile, house, random_bits)
                }
            {
                continue;
            }
            /* Special houses that there can be only one of. */
            self.set_flags(self.flags() | oneof);
            self.build_town_house(
                t,
                tile,
                house,
                random_bits,
                false,
                extra_flags().test(HouseExtraFlag::BuildingIsProtected),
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
                state.simulation.exclusivity = CompanyID::INVALID.base();
            }
        }
        /* Check for active failed bribe cooloff periods and decrement them. */
        // Company traversal is external, so this borrow ends before it.
        let mut company = (self.services.next_company)(0);
        while company != CompanyID::INVALID.base() {
            // SAFETY: Live canonical owner; no reference spans the next pool callback.
            unsafe {
                let unwanted = &mut (*self.owner).simulation.unwanted[usize::from(company)];
                if *unwanted != 0 {
                    *unwanted -= 1;
                }
            }
            company = (self.services.next_company)(company + 1);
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
        let mut company = (self.services.next_company)(0);
        while company != CompanyID::INVALID.base() {
            // SAFETY: Immediate field update; borrow ends before pool traversal.
            unsafe {
                let rating = &mut (*self.owner).simulation.ratings[usize::from(company)];
                if i32::from(*rating) < RATING_GROWTH_MAXIMUM {
                    *rating = RATING_GROWTH_MAXIMUM.min(i32::from(*rating) + RATING_GROWTH_UP_STEP)
                        as i16;
                }
            }
            company = (self.services.next_company)(company + 1);
        }
        self.for_all_stations_near_town(|c, st| {
            let activity = unsafe { crate::station_service::activity((c.owner)(st)) };
            let active = activity.time_since_load <= 20 || activity.time_since_unload <= 20;
            let commands = unsafe { &*(self.services.station_commands)() };
            let world = unsafe { &*commands.station };
            let owner = (world.station_owner)(st);
            if !(self.services.company_valid)(owner) {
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
                *rating = crate::math::clamp(
                    i32::from(*rating),
                    RATING_MINIMUM,
                    RATING_MAXIMUM,
                    crate::services_assert::native_check,
                ) as i16;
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
            world.assert_with(|| test.depth > 0);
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
        || !(services.company_valid)(company.base())
        || (bulldozer && add < 0)
    {
        return;
    }
    let company = company.base();
    // SAFETY: Valid company, immediate read through original scratch precedence.
    let mut rating = unsafe { get_rating(state, t.shell, CompanyID::from_base(company)) };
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
            have_ratings.set(CompanyID::from_base(company));
            (*state).simulation.have_ratings = have_ratings.base();
            (*state).simulation.ratings[usize::from(company)] = rating as i16;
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
    bulldozer: bool,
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
                bulldozer,
            },
        );
    }
}

/// `Town::GetPercentTransported`: the last-month transported percentage of a cargo.
/// SAFETY: Serialized live owner; no callback or owner borrow survives this call.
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
    "OpenTTDTownAuthorityServices" ["probe"] => AuthorityServices {
        bulldozer,
        town_index,
    };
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
    "OpenTTDTownHouseAvailability" ["probe"] => HouseAvailability {
        zones,
        override_id,
        class_id,
        probability,
        enabled,
    };
    "OpenTTDTownHousePlacement" ["probe"] => HousePlacement {
        min_year,
        max_year,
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

        house_availability,
        house_placement,
        house_population,
        house_flags,
        house_extra_flags,
        house_callbacks,
        road_info,
        dirty_authority,
        dirty_town,
        terraform_price,
        set_road_town,
        exchange_company,
        house_class,
        make_house,

        update_virt,
        house_count,
        build_bridge,
        build_tunnel,
        assert_clear_house,
        houses,
    };
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    extern "C" fn fixture_random(_: *mut std::ffi::c_void) -> u32 {
        0
    }
    /// Shared services over the static fixture map, for the rating test mode.
    fn fixture_shared() -> Services {
        crate::services::fixture(std::ptr::null_mut(), fixture_random)
    }

    /// Serializes the tests that touch process-wide game state: the town owners and index,
    /// the road and tram masks, the price table and the rating-test flag.
    pub(crate) static GLOBAL_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn gui_and_game_threads_share_original_globals() {
        let _guard = GLOBAL_LOCK.lock().unwrap();
        // Spawn/join serializes each access like the native game-state mutex.
        // Size a NewGRF-range house ID on the command thread before ottd:game.
        // SAFETY: Serialized by the lock; no view of the counts is live.
        unsafe {
            let counts = &mut *BUILDING_COUNTS.get();
            counts.ids.resize(4096, 0);
            counts.classes.resize(16, 0);
        }
        let ids = openttd_rust_town_global_id_counts();
        // SAFETY: Serialized by the lock; sized above and not resized until the end.
        let classes = unsafe { (*BUILDING_COUNTS.get()).classes.as_mut_ptr() };
        let mut owner = State {
            id_counts: vec![0; 4096],
            class_counts: vec![0; 16],
            ..State::default()
        };
        owner.simulation.ratings[0] = 77;
        let address = (&raw mut owner) as usize;
        assert!(!generating_exchange(true));
        clear_house_candidates();
        add_house_candidate(110, 1);
        set_town_rating_test_mode(&fixture_shared(), true);
        let (id_pointer, class_pointer, rating) = std::thread::spawn(move || {
            let owner = address as *mut State;
            assert!(generating_exchange(false));
            assert_eq!(take_house_candidate(0), (110, 1));
            add_house_candidate(4095, 1);
            // SAFETY: Owner lives on the suspended parent stack; spawn/join prevents
            // concurrent reads and every index is valid in both sized owners.
            unsafe {
                increase_building(owner, 110, 15);
            }
            {
                // SAFETY: Serialized access; same process-wide test scratch.
                let test = unsafe { &mut *RATING_TEST.get() };
                assert_eq!(test.depth, 1);
                test.ratings.insert(42, -99);
            };
            // SAFETY: The parent does not touch its live owner until this join.
            let rating = unsafe {
                get_rating(
                    owner,
                    std::ptr::without_provenance(42),
                    CompanyID::from_base(0),
                )
            };
            (
                openttd_rust_town_global_id_counts().data as usize,
                // SAFETY: The parent does not touch the counts until this join.
                unsafe { (*BUILDING_COUNTS.get()).classes.as_ptr() } as usize,
                rating,
            )
        })
        .join()
        .unwrap();
        assert_eq!(ids.data as usize, id_pointer);
        assert_eq!(classes as usize, class_pointer);
        assert_eq!(rating, -99);
        assert_eq!(take_house_candidate(0), (4095, 1));
        assert!(!generating_exchange(false));
        // SAFETY: Child has joined; original pointers remain valid without resize.
        unsafe {
            assert_eq!(*ids.data.cast::<u32>().add(110), 1);
            assert_eq!(*classes.add(15), 1);
            assert_eq!(
                get_rating(
                    &raw const owner,
                    std::ptr::without_provenance(42),
                    CompanyID::from_base(0)
                ),
                -99
            );
            decrease_building(&raw mut owner, 110, 15);
            assert_eq!(*ids.data.cast::<u32>().add(110), 0);
            assert_eq!(*classes.add(15), 0);
        }
        assert_eq!(owner.id_counts[110], 0);
        set_town_rating_test_mode(&fixture_shared(), false);
        // SAFETY: Test scratch is disabled; the live owner's rating is restored.
        assert_eq!(
            unsafe {
                get_rating(
                    &raw const owner,
                    std::ptr::without_provenance(42),
                    CompanyID::from_base(0),
                )
            },
            77
        );
        // SAFETY: Serialized by the lock; the views above are no longer used.
        unsafe {
            let counts = &mut *BUILDING_COUNTS.get();
            counts.ids.clear();
            counts.classes.clear();
        }
    }
}

#[cfg(test)]
mod policy_tests {
    use super::*;
    use crate::economy_type::ExpensesType;
    use crate::services::{CommandCost, CommandCostStorage};
    use std::cell::Cell;
    use std::fmt::Write;
    use std::ptr;

    // Process-wide rating scratch also belongs to the existing cross-thread test.
    // Callback state is local to this fixture thread; no production storage changes.
    thread_local! {
        static COMPANY: Cell<u8> = const { Cell::new(0) };
        static VALID: Cell<u32> = const { Cell::new(0) };
        static DIRTY: Cell<u32> = const { Cell::new(0) };
        static CLOSEST: Cell<u32> = const { Cell::new(0) };
        static COUNCIL: Cell<u8> = const { Cell::new(0) };
        static CHEAT: Cell<bool> = const { Cell::new(false) };
        static ABSENT: Cell<bool> = const { Cell::new(false) };
        static OWNER: Cell<*mut State> = const { Cell::new(ptr::null_mut()) };
        /// The corpus's 64 by 64 map, whose tile 129 is a house unless the town is absent.
        static TILES: Cell<*mut crate::map_func::BaseTileLayout> = const { Cell::new(ptr::null_mut()) };
    }
    extern "C" fn valid(company: u8) -> bool {
        VALID.set(VALID.get() + 1);
        company == 0 || company == 4
    }
    extern "C" fn dirty(town: u32) {
        assert_eq!(town, 17);
        DIRTY.set(DIRTY.get() + 1);
    }
    extern "C" fn unused_random(_: *mut std::ffi::c_void) -> u32 {
        unreachable!()
    }
    extern "C" fn company() -> u8 {
        COMPANY.get()
    }
    extern "C" fn bulldozer() -> bool {
        CHEAT.get()
    }
    extern "C" fn town_index(_: *const crate::town_type::TownHandle) -> u16 {
        17
    }
    /// `CalcClosestTownFromTile`'s town count, which `ClosestTownFromTile` calls once on
    /// the absent town's clear tile: one of its two counted calls.
    extern "C" fn no_towns() -> usize {
        CLOSEST.set(CLOSEST.get() + 1);
        0
    }
    /// `Town::GetByTile`'s town index, which `ClosestTownFromTile` calls once on the
    /// house tile: the other of its two counted calls.
    extern "C" fn index(tile: u32) -> u16 {
        assert_eq!(tile, 129);
        CLOSEST.set(CLOSEST.get() + 1);
        17
    }
    extern "C" fn by_id(id: u32) -> *mut crate::town_type::TownHandle {
        assert_eq!(id, 17);
        assert!(!ABSENT.get());
        OWNER.get().cast()
    }
    extern "C" fn owner(town: *const crate::town_type::TownHandle) -> *mut State {
        assert_eq!(town.cast_mut().cast::<State>(), OWNER.get());
        OWNER.get()
    }
    fn shared() -> Services {
        let mut services = crate::services::fixture(ptr::null_mut(), unused_random);
        services.company_valid = valid;
        services.current_company = company;
        services.town_count = no_towns;
        services.town_index = index;
        services.town_by_id = by_id;
        services.town_owner = owner;
        services.map = crate::map_func::fixture::statics();
        // The authority cases' tolerance cell and the default 20-tile authority distance.
        services.settings = Box::leak(Box::new(crate::settings_type::SettingAddresses {
            town_council_tolerance: COUNCIL.with(Cell::as_ptr),
            dist_local_authority: Box::leak(Box::new(20_u8)),
            ..crate::settings_type::SettingAddresses::NULL
        }));
        services
    }
    extern "C" fn unexpected_map_log_x() -> u32 {
        unreachable!("unexpected Leaves::map_log_x")
    }
    extern "C" fn unexpected_generating_world() -> bool {
        unreachable!("unexpected Leaves::generating_world")
    }
    extern "C" fn unexpected_climate() -> u8 {
        unreachable!("unexpected Leaves::climate")
    }
    extern "C" fn unexpected_house_availability(_: u16) -> HouseAvailability {
        unreachable!("unexpected Leaves::house_availability")
    }
    extern "C" fn unexpected_house_placement(_: u16) -> HousePlacement {
        unreachable!("unexpected Leaves::house_placement")
    }
    extern "C" fn unexpected_house_population(_: u16) -> u8 {
        unreachable!("unexpected Leaves::house_population")
    }
    extern "C" fn unexpected_house_flags(_: u16) -> u8 {
        unreachable!("unexpected Leaves::house_flags")
    }
    extern "C" fn unexpected_house_extra_flags(_: u16) -> u8 {
        unreachable!("unexpected Leaves::house_extra_flags")
    }
    extern "C" fn unexpected_house_callbacks(_: u16) -> u16 {
        unreachable!("unexpected Leaves::house_callbacks")
    }
    extern "C" fn unexpected_road_info(_: u8) -> RoadChoice {
        unreachable!("unexpected Leaves::road_info")
    }
    extern "C" fn unexpected_dirty_town(_: u32) {
        unreachable!("unexpected Leaves::dirty_town")
    }
    extern "C" fn unexpected_terraform_price() -> i64 {
        unreachable!("unexpected Leaves::terraform_price")
    }
    extern "C" fn unexpected_set_road_town(_: u32, _: u32) {
        unreachable!("unexpected Leaves::set_road_town")
    }
    extern "C" fn unexpected_exchange_company(_: u32) -> u32 {
        unreachable!("unexpected Leaves::exchange_company")
    }
    extern "C" fn unexpected_house_class(_: u16) -> u16 {
        unreachable!("unexpected Leaves::house_class")
    }
    extern "C" fn unexpected_make_house(_: u32, _: u32, _: u32, _: u32) {
        unreachable!("unexpected Leaves::make_house")
    }
    extern "C" fn unexpected_update_virt(_: *mut crate::town_type::TownHandle) {
        unreachable!("unexpected Leaves::update_virt")
    }
    extern "C" fn unexpected_house_count() -> u32 {
        unreachable!("unexpected Leaves::house_count")
    }
    extern "C" fn unexpected_build_bridge(_: u32, _: u32, _: u32, _: u32, _: u32) -> bool {
        unreachable!("unexpected Leaves::build_bridge")
    }
    extern "C" fn unexpected_build_tunnel(_: u32, _: u32, _: u32) -> bool {
        unreachable!("unexpected Leaves::build_tunnel")
    }
    extern "C" fn unexpected_assert_clear_house(_: bool) {
        unreachable!("unexpected Leaves::assert_clear_house")
    }
    fn leaves() -> Leaves {
        Leaves {
            shared: std::ptr::null(),
            map_log_x: unexpected_map_log_x,
            environment: crate::services::EnvironmentServices {
                editor: unexpected_generating_world,
                freeform_edges: unexpected_generating_world,
            },
            climate: unexpected_climate,
            house_availability: unexpected_house_availability,
            house_placement: unexpected_house_placement,
            house_population: unexpected_house_population,
            house_flags: unexpected_house_flags,
            house_extra_flags: unexpected_house_extra_flags,
            house_callbacks: unexpected_house_callbacks,
            road_info: unexpected_road_info,
            dirty_authority: dirty,
            dirty_town: unexpected_dirty_town,
            terraform_price: unexpected_terraform_price,
            set_road_town: unexpected_set_road_town,
            exchange_company: unexpected_exchange_company,
            house_class: unexpected_house_class,
            make_house: unexpected_make_house,
            update_virt: unexpected_update_virt,
            house_count: unexpected_house_count,
            build_bridge: unexpected_build_bridge,
            build_tunnel: unexpected_build_tunnel,
            assert_clear_house: unexpected_assert_clear_house,
            houses: ptr::null(),
        }
    }

    /// Compare regenerated `"<kind> <inputs> <outputs>"` rows with the kind's oracle section,
    /// which stores only the outputs; the input field counts are the header's.
    fn check_rows(kind: char, actual: &[String], count: usize) {
        let inputs = match kind {
            'H' => 4,
            'R' => 8,
            'Z' => 1,
            'A' => 9,
            'P' => 2,
            _ => unreachable!("unknown policy oracle kind {kind}"),
        };
        let oracle = crate::oracle::parse(include_str!("town/policy-oracle.txt"));
        assert_eq!(actual.len(), count);
        let rows = actual.iter().map(|row| {
            let fields: Vec<&str> = row.split(' ').collect();
            (fields[..=inputs].join(" "), fields[inputs + 1..].join(" "))
        });
        assert_eq!(
            crate::oracle::check(&oracle, &kind.to_string(), rows),
            count
        );
    }
    fn supplied_history(
        count: usize,
        production: u32,
        transported: u32,
        stride: u32,
    ) -> Vec<SuppliedHistory> {
        (0..count)
            .map(|i| SuppliedHistory {
                production: production.wrapping_add((i as u32).wrapping_mul(stride)),
                transported: transported.wrapping_add((i as u32).wrapping_mul(stride)),
            })
            .collect()
    }
    #[test]
    fn histories_match_original_policy_corpus() {
        let mut rows = Vec::new();
        // Exact 4 x 5 x 5 x 4 input order from CompareHistories.
        for case in 0..400 {
            let count = [1, 3, 4, 61][case / 100];
            let production = [0_u32, 1, 0x7fff_ffff, 0x8000_0000, u32::MAX][(case / 20) % 5];
            let transported = [0_u32, 1, 0x7fff_ffff, 0x8000_0000, u32::MAX][(case / 4) % 5];
            let stride = [0_u32, 17, 0x4000_0000, 0x8000_0000][case % 4];
            let history = supplied_history(count, production, transported, stride);
            let result = <SuppliedHistory as crate::history::HistoryElement>::sum_history(&history);
            rows.push(format!(
                "H {count} {production} {transported} {stride} {} {}",
                result.production, result.transported
            ));
        }
        check_rows('H', &rows, 400);
    }
    #[test]
    fn radii_match_original_policy_corpus() {
        let mut town = State::default();
        let mut rows = Vec::new();
        for houses in (0..=100).chain([1000, 10000, 0x100_0000, 0x7fff_ffff, 0x8000_0000, u32::MAX])
        {
            town.simulation.num_houses = houses;
            // SAFETY: Live local canonical owner, no callbacks.
            unsafe {
                update_town_radius(&raw mut town);
            }
            let mut row = format!("Z {houses}");
            for value in town.simulation.radius {
                write!(row, " {value}").unwrap();
            }
            rows.push(row);
        }
        check_rows('Z', &rows, 107);
    }
    #[test]
    fn percent_transported_matches_original_policy_corpus() {
        let mut rows = Vec::new();
        for production in [0, 1, 255, 256, 0x100_0000, u32::MAX] {
            for transported in [0, 1, 255, 256, 0x100_0000, u32::MAX] {
                let history = SuppliedHistory {
                    production,
                    transported,
                };
                // SAFETY: Live typed supplied-history record.
                let result = unsafe { openttd_rust_town_percent_transported(&raw const history) };
                rows.push(format!("P {production} {transported} {result}"));
            }
        }
        check_rows('P', &rows, 36);
    }
    struct Ratings {
        town: Box<State>,
        leaves: Leaves,
        shared: Services,
        rows: Vec<String>,
        depth: u32,
    }
    impl Ratings {
        fn new() -> Self {
            Self {
                town: Box::default(),
                leaves: leaves(),
                shared: shared(),
                rows: Vec::new(),
                depth: 0,
            }
        }
        fn reset(&mut self, initial: i16) {
            self.town.simulation.ratings.fill(initial);
            self.town.simulation.have_ratings = 0;
        }
        fn mode(&mut self, enabled: bool) {
            set_town_rating_test_mode(&self.shared, enabled);
            if enabled {
                self.depth += 1;
            } else {
                self.depth -= 1;
            }
        }
        fn change(&mut self, add: i32, maximum: i32, company: u8, flags: [bool; 3]) {
            let [no_modify, bulldozer, null_town] = flags;
            VALID.set(0);
            DIRTY.set(0);
            let state = if null_town {
                ptr::null_mut()
            } else {
                &raw mut *self.town
            };
            // SAFETY: Local owner/tables live throughout; 42 models the single native
            // shell address, deliberately stable across canonical owner replacement.
            unsafe {
                openttd_rust_town_change_rating(
                    &raw const self.leaves,
                    &raw const self.shared,
                    state,
                    17,
                    42,
                    company,
                    add,
                    maximum,
                    if no_modify {
                        DoCommandFlags::from_element(DoCommandFlag::NoModifyTownRating).base()
                    } else {
                        0
                    },
                    bulldozer,
                );
            }
            let mut row = format!(
                "R {} {add} {maximum} {company} {} {} {} {} {} {} {}",
                self.rows.len(),
                u8::from(self.depth != 0),
                u8::from(no_modify),
                u8::from(bulldozer),
                u8::from(null_town),
                VALID.get(),
                DIRTY.get(),
                self.town.simulation.have_ratings
            );
            for value in self.town.simulation.ratings {
                write!(row, " {value}").unwrap();
            }
            // SAFETY: Only the original fixture's two valid companies read ratings.
            let rating = if company == 0 || company == 4 {
                unsafe {
                    get_rating(
                        &raw const *self.town,
                        std::ptr::without_provenance(42),
                        CompanyID::from_base(company),
                    )
                }
            } else {
                0
            };
            write!(row, " {rating}").unwrap();
            self.rows.push(row);
        }
    }
    #[test]
    fn ratings_match_original_policy_corpus() {
        let _guard = super::tests::GLOBAL_LOCK.lock().unwrap();
        let mut r = Ratings::new();
        for initial in [-32768, -1000, 0, 1000, 32767] {
            for add in [-40000, -1, 0, 1, 40000] {
                for maximum in [-50000, -1000, 0, 1000, 50000] {
                    r.reset(initial);
                    r.change(add, maximum, 0, [false; 3]);
                    r.change(add, maximum, 4, [false; 3]);
                    r.reset(initial);
                    r.mode(true);
                    r.change(add, maximum, 0, [false; 3]);
                    r.mode(true);
                    r.change(add, maximum, 4, [false; 3]);
                    r.mode(false);
                    r.change(-add, maximum, 0, [false; 3]);
                    r.mode(false);
                    r.change(add, maximum, 0, [true, false, false]);
                    r.change(add, maximum, 255, [false; 3]);
                    r.change(add, maximum, 4, [false, true, false]);
                    r.change(add, maximum, 0, [false, false, true]);
                }
            }
        }
        r.reset(10);
        r.mode(true);
        r.change(100, 1000, 0, [false; 3]);
        r.mode(true);
        // Replace the canonical owner allocation while retaining its native shell key.
        drop(std::mem::take(&mut r.town));
        r.reset(-100);
        r.change(1, 1000, 4, [false; 3]);
        r.mode(false);
        r.change(-1, -1000, 0, [false; 3]);
        r.mode(false);
        r.mode(true);
        r.change(1, 1000, 4, [false; 3]);
        r.mode(false);
        check_rows('R', &r.rows, 1129);
    }
    #[repr(C)]
    #[derive(Default)]
    struct Cost {
        ok: bool,
        error: u32,
        parameter: u64,
    }
    extern "C" fn zero(out: *mut crate::services::CommandCost) {
        // SAFETY: Stack-owned typed result passed synchronously to the real entry.
        unsafe {
            *out.cast::<Cost>() = Cost {
                ok: true,
                ..Cost::default()
            };
        }
    }
    extern "C" fn error(out: *mut crate::services::CommandCost, error: u32, parameter: u64) {
        /* Both authority entries fail only with the local authority's refusal. The policy
         * oracle records it as its reference fixture's token 19, so the raw ID is checked
         * before it is written as that token. */
        assert_eq!(
            error,
            STR_ERROR_LOCAL_AUTHORITY_REFUSES_TO_ALLOW_THIS.base()
        );
        let error = 19;
        // SAFETY: Same typed result lifetime as zero.
        unsafe {
            *out.cast::<Cost>() = Cost {
                ok: false,
                error,
                parameter,
            };
        }
    }
    fn costs() -> crate::services::CommandCostServices {
        extern "C" fn unexpected_construct(_: *mut CommandCostStorage) -> *mut CommandCost {
            unreachable!("unexpected CommandCostServices::construct")
        }
        extern "C" fn unexpected_destroy(_: *mut CommandCost) {
            unreachable!("unexpected CommandCostServices::destroy")
        }
        extern "C" fn unexpected_error(_: *mut CommandCost, _: u32) {
            unreachable!("unexpected CommandCostServices::error")
        }
        extern "C" fn unexpected_expense_money(_: *mut CommandCost, _: u8, _: i64) {
            unreachable!("unexpected CommandCostServices::expense_money")
        }
        extern "C" fn unexpected_error_extra(_: *mut CommandCost, _: u32, _: u32) {
            unreachable!("unexpected CommandCostServices::error_extra")
        }
        extern "C" fn unexpected_add(_: *mut CommandCost, _: *mut CommandCost) {
            unreachable!("unexpected CommandCostServices::add")
        }
        extern "C" fn unexpected_move_cost(_: *mut CommandCost, _: *mut CommandCost) {
            unreachable!("unexpected CommandCostServices::move_cost")
        }
        extern "C" fn unexpected_amount(_: *mut CommandCost, _: i64) {
            unreachable!("unexpected CommandCostServices::amount")
        }
        extern "C" fn unexpected_success(_: *const CommandCost) -> bool {
            unreachable!("unexpected CommandCostServices::success")
        }
        extern "C" fn unexpected_error_message(_: *const CommandCost) -> u32 {
            unreachable!("unexpected CommandCostServices::error_message")
        }
        extern "C" fn unexpected_money(_: *const CommandCost) -> i64 {
            unreachable!("unexpected CommandCostServices::money")
        }
        extern "C" fn unexpected_expense(_: *const CommandCost) -> ExpensesType {
            unreachable!("unexpected CommandCostServices::expense")
        }
        extern "C" fn unexpected_make_error(_: *mut CommandCost, _: u32) {
            unreachable!("unexpected CommandCostServices::make_error")
        }
        extern "C" fn unexpected_encode_owned_by(
            _: *mut CommandCost,
            _: crate::company_type::Owner,
            _: crate::tile_type::TileIndex,
        ) {
            unreachable!("unexpected CommandCostServices::encode_owned_by")
        }
        extern "C" fn unexpected_error_owner(_: *mut CommandCost, _: crate::company_type::Owner) {
            unreachable!("unexpected CommandCostServices::error_owner")
        }
        crate::services::CommandCostServices {
            construct: unexpected_construct,
            destroy: unexpected_destroy,
            zero,
            error: unexpected_error,
            expense_money: unexpected_expense_money,
            error_extra: unexpected_error_extra,
            error_param: error,
            add: unexpected_add,
            move_cost: unexpected_move_cost,
            amount: unexpected_amount,
            success: unexpected_success,
            error_message: unexpected_error_message,
            money: unexpected_money,
            expense: unexpected_expense,
            make_error: unexpected_make_error,
            encode_owned_by: unexpected_encode_owned_by,
            error_owner: unexpected_error_owner,
            set_encoded_message: crate::test_tables::unreachable2,
        }
    }

    fn authority_result(
        authority: &AuthorityServices,
        services: &Services,
        costs: &crate::services::CommandCostServices,
        args: (u8, *const crate::town_type::TownHandle, bool),
    ) -> Cost {
        let (kind, shell, no_test) = args;
        let mut cost = Cost::default();
        let out = (&raw mut cost).cast();
        // SAFETY: Real production dispatch; typed result and immutable tables
        // outlive this call. No reference to the owner crosses a callback.
        unsafe {
            if kind == 2 {
                openttd_rust_town_authority_station(authority, services, costs, out, 129, no_test);
            } else {
                openttd_rust_town_authority_remove(
                    authority, services, costs, out, shell, no_test, kind,
                );
            }
        }
        cost
    }
    fn authority_case(town: *mut State, rows: &mut Vec<String>, case: usize) {
        // Mixed-radix order is the retiring 3 x 4 x 2 x 2 x 2 x 26 x 2
        // input nest. All three action kinds are still observed for every input.
        let company = [0, 4, 255][case / 1664];
        let council = ((case / 416) % 4) as u8;
        let no_test = (case / 208) & 1 != 0;
        let cheat = (case / 104) & 1 != 0;
        let absent = (case / 52) & 1 != 0;
        let rating = [
            -32768, -1001, -1000, -999, -201, -200, -199, 15, 16, 17, 63, 64, 65, 111, 112, 113,
            143, 144, 145, 207, 208, 209, 399, 400, 401, 32767,
        ][(case / 2) % 26];
        let testing = case & 1 != 0;
        let services = shared();
        let leaves = leaves();
        let costs = costs();
        let authority = AuthorityServices {
            bulldozer,
            town_index,
        };
        COMPANY.set(company);
        COUNCIL.set(council);
        CHEAT.set(cheat);
        ABSENT.set(absent);
        // SAFETY: Tile 129 of the test's live 64 by 64 map; no reader is live.
        unsafe {
            (*TILES.get().add(129)).kind = if absent {
                crate::tile_type::TileType::MP_CLEAR.to_underlying() << 4
            } else {
                crate::tile_type::TileType::MP_HOUSE.to_underlying() << 4
            };
        }
        // SAFETY: Serialized local canonical owner; the field borrow ends here.
        unsafe {
            (*town).simulation.ratings.fill(rating);
        }
        if testing {
            set_town_rating_test_mode(&services, true);
            set_town_rating_test_mode(&services, true);
            // SAFETY: Local owner/tables remain live, shell key is the owner address.
            unsafe {
                openttd_rust_town_change_rating(
                    &raw const leaves,
                    &raw const services,
                    town,
                    17,
                    town as usize,
                    company,
                    -40000,
                    -1000,
                    0,
                    cheat,
                );
            }
        }
        for kind in 0..3 {
            VALID.set(0);
            CLOSEST.set(0);
            let shell = if absent {
                ptr::null()
            } else {
                town.cast_const().cast()
            };
            let cost = authority_result(&authority, &services, &costs, (kind, shell, no_test));
            rows.push(format!(
                "A {} {company} {council} {} {} {} {rating} {} {kind} {} {} {} {} {}",
                rows.len(),
                u8::from(no_test),
                u8::from(cheat),
                u8::from(absent),
                u8::from(testing),
                u8::from(cost.ok),
                cost.error,
                cost.parameter,
                VALID.get(),
                CLOSEST.get()
            ));
        }
        if testing {
            set_town_rating_test_mode(&services, false);
            set_town_rating_test_mode(&services, false);
        }
    }
    #[test]
    fn authority_matches_original_policy_corpus() {
        let _guard = super::tests::GLOBAL_LOCK.lock().unwrap();
        let mut town = State::default();
        OWNER.set(&raw mut town);
        // A 64 by 64 map of houses with assertions off; each case writes tile 129's
        // type, so a lookup of any other tile reaches `index`'s tile check.
        let mut base: Vec<_> = (0..4096)
            .map(|_| crate::map_func::BaseTileLayout {
                kind: crate::tile_type::TileType::MP_HOUSE.to_underlying() << 4,
                height: 0,
                m2: 0,
                m1: 0,
                m3: 0,
                m4: 0,
                m5: 0,
            })
            .collect();
        let extended: Vec<_> = (0..4096)
            .map(|_| crate::map_func::ExtendedTileLayout {
                m6: 0,
                m7: 0,
                m8: 0,
            })
            .collect();
        TILES.set(base.as_mut_ptr());
        crate::map_func::fixture::set(
            crate::map_func::TileTypeAllocation {
                base: TILES.get(),
                extended: extended.as_ptr(),
                count: 4096,
                assertions: false,
            },
            6,
        );
        let mut rows = Vec::new();
        for case in 0..4992 {
            authority_case(&raw mut town, &mut rows, case);
        }
        crate::map_func::fixture::set(
            crate::map_func::TileTypeAllocation {
                base: ptr::null(),
                extended: ptr::null(),
                count: 0,
                assertions: false,
            },
            6,
        );
        TILES.set(ptr::null_mut());
        OWNER.set(ptr::null_mut());
        check_rows('A', &rows, 14976);
    }
}

/// `GrowTownWithTunnel` and `CanRoadContinueIntoNextTile` over the retired
/// `town-reference-gaps.cpp` fixture's controlled map (#736 W), frozen from the unchanged
/// original only (`town/tunnel-oracle.txt`).
#[cfg(test)]
mod tunnel_tests {
    use super::*;
    use crate::oracle;
    use crate::road_type::RoadTypes;
    use crate::test_tables::{SHARED, TOWN_LEAVES};
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::fmt::Write as _;
    use std::ptr;

    const ORACLE: &str = include_str!("town/tunnel-oracle.txt");
    const TOWN: u32 = 17;
    const START: u32 = 512 * 1024 + 512;
    const MP_ROAD: u32 = 2;
    const MP_RAILWAY: u32 = 1;
    const MP_STATION: u32 = 5;
    const MP_TUNNELBRIDGE: u32 = 9;
    const TRANSPORT_ROAD: u32 = 1;

    /// One fixture tile; absent tiles read as the default.
    #[derive(Clone, Copy)]
    struct Tile {
        kind: u32,
        slope: u32,
        z: u32,
        roads: u32,
        stop: u32,
        facing: u32,
        transport: u32,
        valid: bool,
    }
    const DEFAULT_TILE: Tile = Tile {
        kind: 0,
        slope: 0,
        z: 4,
        roads: 0,
        stop: 0,
        facing: 0,
        transport: TRANSPORT_ROAD,
        valid: true,
    };

    /// The fixture's world: map, command outcomes, setting and the observed trace.
    #[derive(Clone)]
    struct World {
        direction: u32,
        population: u32,
        tiles: HashMap<u32, Tile>,
        /// The fixture's failing command: 0 road test, 1 tunnel test, 2 tunnel execute.
        failure: Option<u32>,
        allow_crossings: bool,
        trace: Vec<[u32; 7]>,
        effects: u32,
        draws: u32,
    }

    thread_local! {
        static WORLD: RefCell<Option<World>> = const { RefCell::new(None) };
    }
    fn with<R>(f: impl FnOnce(&mut World) -> R) -> R {
        WORLD.with(|world| f(world.borrow_mut().as_mut().expect("fixture world")))
    }
    fn at(tile: u32) -> Tile {
        if tile >= 1024 * 1024 || tile % 1024 == 1023 || tile / 1024 == 1023 {
            return Tile {
                valid: false,
                ..DEFAULT_TILE
            };
        }
        with(|w| w.tiles.get(&tile).copied().unwrap_or(DEFAULT_TILE))
    }
    fn offset(direction: u32) -> i32 {
        [-1, 1024, 1, -1024][direction as usize]
    }
    fn along(w: &World, distance: i32) -> u32 {
        START.wrapping_add_signed(distance * offset(w.direction))
    }
    fn tile(w: &mut World, distance: i32) -> &mut Tile {
        let index = along(w, distance);
        w.tiles.entry(index).or_insert(DEFAULT_TILE)
    }
    fn trace(entry: [u32; 7]) {
        with(|w| w.trace.push(entry));
    }

    extern "C" fn map_log_x() -> u32 {
        10
    }
    extern "C" fn road_info(id: u8) -> RoadChoice {
        trace([24, u32::from(id), 0, 0, 0, 0, 0]);
        RoadChoice {
            introduction_date: crate::timer_game_calendar::CalendarDate::from_base(0),
            max_speed: 50,
            town_build: true,
        }
    }
    thread_local! {
        static OWNER: RefCell<State> = RefCell::new(State::default());
    }
    extern "C" fn town_owner_by_id(id: u32) -> *mut State {
        assert_eq!(id, TOWN);
        OWNER.with(RefCell::as_ptr)
    }
    extern "C" fn build_tunnel(tile: u32, road_type: u32, execute: u32) -> bool {
        trace([5, 0, tile, road_type, execute, 0, 0]);
        with(|w| {
            /* A failing execute can leave effects; the original ignores its return. */
            if execute != 0 {
                w.effects += 1;
            }
            w.failure != Some(if execute != 0 { 2 } else { 1 })
        })
    }
    extern "C" fn random(_: *mut std::ffi::c_void) -> u32 {
        with(|w| w.draws += 1);
        0
    }
    extern "C" fn town_by_id(id: u32) -> *mut crate::town_type::TownHandle {
        assert_eq!(id, TOWN);
        ptr::NonNull::dangling().as_ptr()
    }
    extern "C" fn tile_valid(id: u32) -> bool {
        at(id).valid
    }
    extern "C" fn tile_slope(id: u32) -> u8 {
        at(id).slope as u8
    }
    extern "C" fn tile_z(id: u32) -> i32 {
        at(id).z as i32
    }
    extern "C" fn road_bits(id: u32, road_tram: u8, straight: bool) -> u8 {
        assert!(road_tram == 0 && straight);
        at(id).roads as u8
    }

    fn build_road(
        _: *const crate::road_cmd::CommandContext,
        flags: DoCommandFlags,
        tile: TileIndex,
        rcmd: RoadBits,
        rt: RoadType,
        town: TownID,
    ) -> bool {
        assert_eq!(flags.base(), 10);
        trace([
            1,
            u32::from(town.base()),
            tile.base(),
            u32::from(rcmd.to_underlying()),
            u32::from(rt.to_underlying()),
            0,
            0,
        ]);
        with(|w| w.failure != Some(0))
    }

    /// The fixture's map arrays, 1024 by 1024 tiles, and the tiles the last case wrote.
    type MapArrays = (
        Vec<crate::map_func::BaseTileLayout>,
        Vec<crate::map_func::ExtendedTileLayout>,
        Vec<u32>,
    );
    thread_local! {
        static MAP: RefCell<MapArrays> = const {
            RefCell::new((Vec::new(), Vec::new(), Vec::new()))
        };
    }

    /// Install the map arrays the in-place road readers see: each fixture tile's type and, for
    /// an `MP_ROAD` tile, its `RoadTileType` (`RoadTileType::Depot` where `stop` is 3) and its
    /// depot facing in m5. An `MP_STATION` tile whose `stop` is 1 (drive-through) or 2 (bay) is a
    /// bus stop: `StationType::Bus` in m6, and its facing as the graphics in m5, offset by
    /// `GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET` for a drive-through stop. Every other field and tile
    /// stays zero.
    fn install_map(tiles: &HashMap<u32, Tile>) {
        MAP.with(|map| {
            let (base, extended, written) = &mut *map.borrow_mut();
            if base.is_empty() {
                // Every tile starts `Deleted`, so an animation start leaves the
                // process-wide animated-tile list as it is.
                extended.resize_with(1 << 20, || crate::map_func::ExtendedTileLayout {
                    m6: crate::animated_tile_map::AnimatedTileState::Deleted.to_underlying(),
                    m7: 0,
                    m8: 0,
                });
                base.resize_with(1 << 20, || crate::map_func::BaseTileLayout {
                    kind: 0,
                    height: 0,
                    m2: 0,
                    m1: 0,
                    m3: 0,
                    m4: 0,
                    m5: 0,
                });
            }
            for index in written.drain(..) {
                base[index as usize].kind = 0;
                base[index as usize].m5 = 0;
                extended[index as usize].m6 = 0;
            }
            for (&index, tile) in tiles {
                let Some(fields) = base.get_mut(index as usize) else {
                    continue;
                };
                fields.kind = (tile.kind << 4) as u8;
                if tile.kind == MP_ROAD {
                    let road_tile_type = if tile.stop == 3 {
                        crate::road_map::RoadTileType::Depot
                    } else {
                        crate::road_map::RoadTileType::Normal
                    };
                    fields.m5 = road_tile_type.to_underlying() << 6 | tile.facing as u8;
                }
                if tile.kind == MP_TUNNELBRIDGE {
                    // A tunnel portal, as `MakeRoadTunnel` writes its m5.
                    fields.m5 = (tile.transport as u8) << 2 | tile.facing as u8;
                }
                if tile.kind == MP_STATION && matches!(tile.stop, 1 | 2) {
                    let offset = if tile.stop == 1 {
                        crate::station_map::GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET
                    } else {
                        0
                    };
                    fields.m5 = offset + tile.facing as u8;
                    extended[index as usize].m6 =
                        crate::station_type::StationType::Bus.to_underlying() << 3;
                }
                written.push(index);
            }
            crate::map_func::fixture::set(
                crate::map_func::TileTypeAllocation {
                    base: base.as_ptr(),
                    extended: extended.as_ptr(),
                    count: 1 << 20,
                    assertions: false,
                },
                10,
            );
        });
    }

    /// Run `GrowTownWithTunnel` on one fixture; output `result effects draws | trace...`.
    fn run(world: World) -> String {
        let population = world.population;
        let direction = world.direction;
        install_map(&world.tiles);
        WORLD.with(|slot| *slot.borrow_mut() = Some(world));
        OWNER.with(|owner| {
            *owner.borrow_mut() = State::default();
            owner.borrow_mut().simulation.population = population;
        });
        let mut leaves = TOWN_LEAVES;
        leaves.map_log_x = map_log_x;
        leaves.road_info = road_info;
        leaves.build_tunnel = build_tunnel;
        let mut services = SHARED;
        services.town_owner_by_id = town_owner_by_id;
        services.map = crate::map_func::fixture::statics();
        services.settings = Box::leak(Box::new(crate::settings_type::SettingAddresses {
            allow_town_level_crossings: Box::leak(Box::new(with(|w| w.allow_crossings))),
            ..crate::settings_type::SettingAddresses::NULL
        }));
        services.random = random;
        services.town_by_id = town_by_id;
        services.tile_valid = tile_valid;
        services.tile_slope = tile_slope;
        services.tile_z = tile_z;
        services.road_bits = road_bits;
        let mut engine = engine(&raw const leaves, &raw const services);
        engine.build_road = build_road;
        let t = TownID::from_base(TOWN as u16);
        let result = engine.bind(t).grow_town_with_tunnel(
            t,
            TileIndex::from_base(START),
            DiagDirection::from_underlying(direction as u8),
        );
        let world = WORLD.with(|slot| slot.borrow_mut().take().expect("fixture world"));
        let mut text = format!("{} {} {}", u8::from(result), world.effects, world.draws);
        for entry in &world.trace {
            text += " |";
            for value in entry {
                let _ = write!(text, " {value}");
            }
        }
        text
    }

    /// The fixture's `Fixture(dir, length, mountain)`.
    fn fixture(direction: u32, length: u32, mountain: bool) -> World {
        let mut w = World {
            direction,
            population: 0,
            tiles: HashMap::new(),
            failure: None,
            allow_crossings: true,
            trace: Vec::new(),
            effects: 0,
            draws: 0,
        };
        tile(&mut w, -1).roads = 1 << (3 - direction);
        for i in 0..=length {
            let t = tile(&mut w, i as i32);
            t.z = if i == 0 || i == length { 4 } else { 5 };
            t.slope = [12, 6, 3, 9][direction as usize];
        }
        if !mountain {
            tile(&mut w, 1).kind = MP_STATION;
        }
        w
    }

    type Case = (String, World);

    /// The obstruction and mountain length matrix.
    fn length_cases(dir: u32) -> Vec<Case> {
        let lengths = [1, 2, 4, 5, 6, 7, 8, 9, 255, 256, 257];
        let populations = [0, 999, 1000, 249_000, 250_000];
        let mut cases = Vec::new();
        for (mountain, length) in [false, true]
            .into_iter()
            .flat_map(|m| lengths.into_iter().map(move |l| (m, l)))
        {
            for population in populations {
                let mut w = fixture(dir, length, mountain);
                w.population = population;
                let label = format!("length={length} population={population} mountain={mountain}");
                cases.push((label, w));
            }
        }
        cases
    }

    /// Entrance and mountain slopes, interleaved per slope.
    fn slope_cases(dir: u32) -> Vec<Case> {
        let mut cases = Vec::new();
        for slope in 0..32 {
            for (place, kind) in [(0, "entrance"), (2, "mountain")] {
                let mut w = fixture(dir, 4, true);
                tile(&mut w, place).slope = slope;
                cases.push((format!("{kind}-slope={slope}"), w));
            }
        }
        cases
    }

    /// Continuation tiles at one end: every type, stop and facing, rail tunnels, then invalid.
    fn continuation_cases(dir: u32, place: i32) -> Vec<Case> {
        let kinds = [0, MP_ROAD, MP_RAILWAY, MP_STATION, MP_TUNNELBRIDGE];
        let mut cases = Vec::new();
        for (kind, stop, facing) in kinds.into_iter().flat_map(|kind| {
            (0..4).flat_map(move |stop| (0..4).map(move |facing| (kind, stop, facing)))
        }) {
            let mut w = fixture(dir, 4, true);
            let t = tile(&mut w, place);
            t.kind = kind;
            t.stop = stop;
            t.facing = facing;
            let label =
                format!("continuation place={place} type={kind} stop={stop} facing={facing}");
            cases.push((label.clone(), w.clone()));
            if kind == MP_TUNNELBRIDGE {
                tile(&mut w, place).transport = 0;
                cases.push((format!("rail-tunnel {label}"), w));
            }
        }
        let mut w = fixture(dir, 4, true);
        tile(&mut w, place).valid = false;
        cases.push((format!("invalid-continuation place={place}"), w));
        cases
    }

    /// One direction of the fixture's `Run()`, in order.
    fn direction_cases(dir: u32) -> Vec<Case> {
        let mut cases = length_cases(dir);
        cases.extend(slope_cases(dir));
        let mut w = fixture(dir, 4, false);
        tile(&mut w, -1).roads = 0;
        cases.push(("disconnected".to_owned(), w));
        cases.extend(continuation_cases(dir, 1));
        cases.extend(continuation_cases(dir, 5));
        for place in 1..=4 {
            let mut w = fixture(dir, 4, true);
            tile(&mut w, place).valid = false;
            cases.push((format!("invalid-mountain-end place={place}"), w));
        }
        let mut w = fixture(dir, 4, true);
        tile(&mut w, 5).kind = MP_RAILWAY;
        w.allow_crossings = false;
        cases.push(("crossing-disabled".to_owned(), w));
        for failure in 0..3 {
            let mut w = fixture(dir, 4, true);
            w.failure = Some(failure);
            cases.push((format!("command-failure={failure}"), w));
        }
        cases
    }

    /// Every case of the fixture's `Run()`, in order, with its inputs.
    fn cases() -> Vec<Case> {
        (0..4)
            .flat_map(|dir| {
                direction_cases(dir)
                    .into_iter()
                    .map(move |(label, w)| (format!("{label} dir={dir}"), w))
            })
            .collect()
    }

    #[test]
    fn tunnel_growth_matches_original_fixture_matrix() {
        let _guard = super::tests::GLOBAL_LOCK.lock().unwrap();
        // The fixture's road-type registry and clock: one road type, 1950-01-01 at date 0.
        // The registry mask is a process-wide scalar serialized by the lock.
        let saved_mask = crate::type_registry::exchange_roadtypes_road(RoadTypes::from_element(
            RoadType::ROADTYPE_ROAD,
        ));
        let saved_date = crate::timer_game_common::calendar_date();
        let saved_year = crate::timer_game_common::calendar_year();
        crate::timer_game_common::set_calendar_date(
            crate::timer_game_calendar::CalendarDate::from_base(0),
        );
        crate::timer_game_common::set_calendar_year(
            crate::timer_game_calendar::CalendarYear::from_base(1950),
        );
        let oracle = oracle::parse(ORACLE);
        let actual: Vec<_> = cases()
            .into_iter()
            .map(|(inputs, world)| (inputs, run(world)))
            .collect();
        crate::type_registry::exchange_roadtypes_road(saved_mask);
        crate::timer_game_common::set_calendar_date(saved_date);
        crate::timer_game_common::set_calendar_year(saved_year);
        assert_eq!(oracle::check(&oracle, "tunnel", actual), 1508);
    }
}

/// The retired `src/tests/town_protocol.hpp` fixture (#736 W, #819 D1): `CmdExpandTown`'s
/// execution, the house tile loop's rebuild, `CmdPlaceHouse`, the skipped lift tick and bound
/// growth, replayed in the fixture's order over its services. Each check is one of the fixture's
/// own; every input state comes from the fixture's earlier steps.
#[cfg(test)]
mod protocol_tests {
    use super::house::{HouseEntry, HouseLoopSpec, HouseLoopTile};
    use super::*;
    use crate::road_type::RoadTypes;
    use crate::services::{CommandCost, CommandCostStorage};
    use crate::test_tables::{
        ANIMATION, CATCHMENT, CLEAR_GROUND, COMMAND_COSTS, COMMANDS, HOUSES, LANDSCAPE,
        LANDSCAPE_TILES, MOVEMENT, SHARED, TILE_OWNERS, TOWN_LEAVES, unreachable0,
    };
    use crate::town_type::TownHandle;
    use crate::window_func::testing::Effect;
    use std::cell::{Cell, RefCell};
    use std::ptr;

    /// The fixture's `TownProtocolWorld`: observable counters and settings.
    #[derive(Default)]
    struct World {
        population: u32,
        draws: u32,
        company: u32,
        owner_reads: u32,
        map_reads: u32,
        square_clears: u32,
        house_callback: bool,
        clear_fails: bool,
        placing: bool,
        house_class: u16,
        roads: u32,
        clears: u32,
        animations: u32,
        landscape_clears: u32,
        house_count: u32,
        writes: Vec<[u32; 4]>,
        /// The tiles `make_house` made houses, with their previous type bytes.
        houses_made: Vec<(u32, u8)>,
        presentation: Vec<Presentation>,
    }
    thread_local! {
        static WORLD: RefCell<World> = RefCell::new(World::default());
        static OWNER: Cell<*mut State> = const { Cell::new(ptr::null_mut()) };
        /// `_settings_client.gui.population_in_label`.
        static LABEL: Cell<bool> = const { Cell::new(true) };
    }
    fn with<R>(f: impl FnOnce(&mut World) -> R) -> R {
        WORLD.with(|world| f(&mut world.borrow_mut()))
    }
    fn owner() -> *mut State {
        OWNER.get()
    }

    extern "C" fn map_log_x() -> u32 {
        with(|w| w.map_reads += 1);
        6
    }
    extern "C" fn no() -> bool {
        false
    }
    extern "C" fn zero_byte() -> u8 {
        0
    }
    extern "C" fn house_availability(_: u16) -> HouseAvailability {
        HouseAvailability {
            zones: 0xFFFF,
            override_id: u16::MAX,
            class_id: with(|w| w.house_class),
            probability: 1,
            enabled: true,
        }
    }
    extern "C" fn house_placement(_: u16) -> HousePlacement {
        HousePlacement {
            min_year: 0,
            max_year: 5000,
        }
    }
    extern "C" fn house_population(house: u16) -> u8 {
        if house == 2 { 0 } else { 10 }
    }
    extern "C" fn house_flags(house: u16) -> u8 {
        if house == 0 || house == 2 { 1 } else { 16 }
    }
    extern "C" fn house_extra_flags(_: u16) -> u8 {
        0
    }
    extern "C" fn house_callbacks(_: u16) -> u16 {
        (1 << 3) | u16::from(with(|w| w.house_callback))
    }
    extern "C" fn road_info(_: u8) -> RoadChoice {
        RoadChoice {
            introduction_date: crate::timer_game_calendar::CalendarDate::from_base(0),
            max_speed: 0,
            town_build: false,
        }
    }
    extern "C" fn town_owner_by_id(_: u32) -> *mut State {
        with(|w| w.owner_reads += 1);
        owner()
    }
    extern "C" fn dirty(_: u32) {}
    extern "C" fn terraform_price() -> i64 {
        0
    }
    extern "C" fn set_road_town(_: u32, _: u32) {}
    extern "C" fn exchange_company(company: u32) -> u32 {
        with(|w| std::mem::replace(&mut w.company, company))
    }
    extern "C" fn house_class(id: u16) -> u16 {
        if id == 2 { 0 } else { with(|w| w.house_class) }
    }
    /// Run `f` on a view of this thread's installed fixture map.
    fn with_map<R>(f: impl FnOnce(&crate::map_func::World<'_>) -> R) -> R {
        let shared = Services {
            map: crate::map_func::fixture::statics(),
            ..crate::test_tables::SHARED
        };
        f(&crate::map_func::World::new(&shared))
    }
    /// `MakeHouseTile`: recorded, and the tile becomes a house in the fixture's map through
    /// `SetTileType`, which the house resolver's tile assertion reads.
    extern "C" fn make_house(tile: u32, town: u32, house: u32, construction: u32) {
        with(|w| w.writes.push([tile, town, house, construction]));
        let tile = TileIndex::from_base(tile);
        let previous = with_map(|map| {
            let previous = map.types.kind(tile).expect("a tile of the fixture map");
            crate::tile_map::set_tile_type(map, tile, TileType::MP_HOUSE, || false);
            previous
        });
        with(|w| w.houses_made.push((tile.base(), previous)));
    }
    /// Give the tiles `make_house` made houses their previous type bytes again, in reverse, so
    /// that the next check starts on the map the fixture's checks were written for.
    fn unmake_houses() {
        let made = with(|w| std::mem::take(&mut w.houses_made));
        with_map(|map| {
            for (tile, previous) in made.into_iter().rev() {
                let _ = map.types.set_kind(TileIndex::from_base(tile), previous);
            }
        });
    }
    extern "C" fn update_virt(town: *mut TownHandle) {
        // SAFETY: The fixture's live owner; no other borrow spans this leaf.
        let population = unsafe { (*owner()).simulation.population };
        with(|w| w.population = population);
        with(|w| w.presentation.push(Presentation::UpdateVirtCoord(town)));
    }
    /// The fixture town's native shell, which `Town::Get` returns for every ID.
    fn town_shell() -> *mut TownHandle {
        ptr::without_provenance_mut(0x7A0)
    }
    /// A native presentation call or a square clear, in the order the code under test made
    /// it.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Presentation {
        Window(crate::window_func::testing::Effect),
        UpdateVirtCoord(*mut TownHandle),
        ClearSquare(u32),
    }
    fn window_call(effect: &crate::window_func::testing::Effect) {
        with(|w| w.presentation.push(Presentation::Window(*effect)));
    }
    extern "C" fn house_count() -> u32 {
        with(|w| w.house_count)
    }
    extern "C" fn next_town(_: u32) -> u32 {
        u32::MAX
    }
    extern "C" fn no_bridge(_: u32, _: u32, _: u32, _: u32, _: u32) -> bool {
        false
    }
    extern "C" fn no_tunnel(_: u32, _: u32, _: u32) -> bool {
        false
    }
    extern "C" fn assert_clear_house(_: bool) {}
    extern "C" fn random(_: *mut std::ffi::c_void) -> u32 {
        with(|w| w.draws += 1);
        0xABCD_EF01
    }
    /// The fixture's road command: count it; a test succeeds and an execution fails.
    fn build_road(
        _: *const crate::road_cmd::CommandContext,
        flags: DoCommandFlags,
        _: TileIndex,
        _: RoadBits,
        _: RoadType,
        _: TownID,
    ) -> bool {
        with(|w| w.roads += 1);
        !flags.test(DoCommandFlag::Execute)
    }
    extern "C" fn success(out: *const CommandCost) -> bool {
        // SAFETY: Every fixture cost is one bool.
        unsafe { *out.cast::<bool>() }
    }

    /// The fixture's `TownProtocolCost`: one success flag, value-initialised to false.
    unsafe extern "C" fn construct(storage: *mut CommandCostStorage) -> *mut CommandCost {
        let cost = storage.cast::<bool>();
        // SAFETY: The storage is the command's own aligned stack capacity.
        unsafe { cost.write(false) };
        cost.cast()
    }
    unsafe extern "C" fn destroy(_: *mut CommandCost) {}
    fn flag(cost: *const CommandCost) -> *mut bool {
        cost.cast::<bool>().cast_mut()
    }
    extern "C" fn expense_money(cost: *mut CommandCost, _: u8, _: i64) {
        // SAFETY: A live fixture cost.
        unsafe { *flag(cost) = true };
    }
    extern "C" fn add(cost: *mut CommandCost, other: *mut CommandCost) {
        // SAFETY: Two live fixture costs.
        unsafe { *flag(cost) &= *flag(other) };
    }
    extern "C" fn money(_: *const CommandCost) -> i64 {
        0
    }
    extern "C" fn zero(cost: *mut CommandCost) {
        // SAFETY: A live fixture cost.
        unsafe { *flag(cost) = true };
    }
    extern "C" fn error(cost: *mut CommandCost, _: u32) {
        // SAFETY: A live fixture cost.
        unsafe { *flag(cost) = false };
    }
    /// The landscape command's scratch result, which `CmdLandscapeClear` constructs for its
    /// tile procedure; `ClearTile_Clear`'s first operation is the next cost write, to it.
    unsafe extern "C" fn landscape_construct(storage: *mut CommandCostStorage) -> *mut CommandCost {
        NEXT_IS_HANDLER_RESULT.set(true);
        // SAFETY: As `construct`.
        unsafe { construct(storage) }
    }
    /// `CommandCost(EXPENSES_CONSTRUCTION)`: the command's own cost succeeds; the tile
    /// procedure's result, `ClearTile_Clear`'s, takes the fixture's outcome.
    extern "C" fn landscape_expense_money(cost: *mut CommandCost, _: u8, _: i64) {
        let ok = !NEXT_IS_HANDLER_RESULT.take() || with(|w| !w.clear_fails);
        // SAFETY: A live fixture cost.
        unsafe { *flag(cost) = ok };
    }
    /// `DoClearSquare`'s redraw, in an executed `ClearTile_Clear` only.
    extern "C" fn landscape_mark_dirty(_: u32) {
        CLEARED_SQUARE.set(true);
    }
    /// The landscape command's one `cost.AddCost(clear_tile_proc(...))` per clear: count each
    /// clear (a placement's tests apart, which clear no square) and apply its result.
    extern "C" fn landscape_add(cost: *mut CommandCost, other: *mut CommandCost) {
        with(|w| {
            let cleared_square = CLEARED_SQUARE.take();
            if w.placing && !cleared_square {
                w.landscape_clears += 1;
            } else {
                w.clears += 1;
            }
        });
        add(cost, other);
    }
    extern "C" fn town_index(_: *const TownHandle) -> u16 {
        0
    }

    /// House 2 is an unpopulated, completed old 1x1 house; its rebuild reaches
    /// `TryBuildTownHouse`.
    extern "C" fn house_entry(_: u32) -> HouseEntry {
        HouseEntry {
            town: house_town(0),
            house: 2,
        }
    }
    extern "C" fn house_town(_: u32) -> TownRef {
        with(|w| w.owner_reads += 1);
        TownRef {
            shell: ptr::null_mut(),
            state: owner(),
            id: TownID::from_base(0),
        }
    }
    extern "C" fn loop_tile(_: u32) -> HouseLoopTile {
        HouseLoopTile {
            age: 255,
            completed: true,
            lift_has_destination: false,
        }
    }
    extern "C" fn house_type(_: u32) -> u16 {
        2
    }
    extern "C" fn completed(_: u32) -> bool {
        true
    }
    extern "C" fn loop_spec(id: u16) -> HouseLoopSpec {
        HouseLoopSpec {
            callbacks: house_callbacks(id),
            flags: house_flags(id),
            population: house_population(id),
            mail: 0,
            minimum_life: 0,
        }
    }
    extern "C" fn cargogen_mode() -> u8 {
        0
    }
    extern "C" fn place_houses() -> u8 {
        2
    }

    /// The callback reenters the town owner through the direct resolver entry; the original
    /// fixture's mutation and success are preserved.
    /// Every house group: counts an animation trigger callback, marks the owner for any
    /// other, and answers no callback result.
    extern "C" fn evaluate(
        _: *const crate::newgrf_spritegroup::SpriteGroup,
        ro: *mut crate::newgrf_spritegroup::ResolverObject,
    ) -> crate::newgrf_spritegroup::ResultValue {
        // SAFETY: The record being resolved.
        let callback = unsafe { (*ro).callback };
        if [
            crate::newgrf_callbacks::CallbackID::CBID_HOUSE_ANIMATION_TRIGGER_CONSTRUCTION_STAGE_CHANGED,
            crate::newgrf_callbacks::CallbackID::CBID_HOUSE_ANIMATION_TRIGGER_TILE_LOOP,
            crate::newgrf_callbacks::CallbackID::CBID_HOUSE_ANIMATION_TRIGGER_WATCHED_CARGO_ACCEPTED,
        ]
        .contains(&callback)
        {
            with(|w| w.animations += 1);
        } else {
            // SAFETY: The fixture's live owner; no other borrow spans this callback.
            unsafe { (*owner()).growth.flags = 0x88 };
        }
        crate::newgrf_spritegroup::ResolverResult::Monostate.into()
    }
    /// The sprite-group table of the fixture's house groups.
    extern "C" fn common() -> *const crate::newgrf_spritegroup::Services {
        static COMMON: std::sync::atomic::AtomicPtr<crate::newgrf_spritegroup::Services> =
            std::sync::atomic::AtomicPtr::new(ptr::null_mut());
        let table = COMMON.load(std::sync::atomic::Ordering::Acquire);
        if !table.is_null() {
            return table;
        }
        let table =
            ptr::from_ref(leak(crate::newgrf_spritegroup::native_table(evaluate))).cast_mut();
        COMMON.store(table, std::sync::atomic::Ordering::Release);
        table
    }
    extern "C" fn house_grffile(
        _: *const crate::house::HouseSpec,
    ) -> *const crate::newgrf::GRFFile {
        ptr::null()
    }
    extern "C" fn house_group(
        _: *const crate::house::HouseSpec,
        _: bool,
    ) -> *const std::ffi::c_void {
        ptr::NonNull::<u8>::dangling().as_ptr().cast()
    }
    /// `HouseSpec::Get(house)`: a distinct token per house, which `spec_house` maps back.
    extern "C" fn animation_spec(house: u16) -> *const crate::house::HouseSpec {
        ptr::without_provenance(usize::from(house) + 1)
    }
    /// The house of a token of `animation_spec`.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a token holds a house ID plus one"
    )]
    extern "C" fn spec_house(spec: *const crate::house::HouseSpec) -> u16 {
        (spec.addr() - 1) as u16
    }

    extern "C" fn yes_tile(_: u32) -> bool {
        true
    }
    extern "C" fn human(_: u8) -> bool {
        true
    }
    extern "C" fn no_town_shell(_: u32) -> *mut TownHandle {
        town_shell()
    }
    extern "C" fn no_road_bits(_: u32, _: u8, _: bool) -> u8 {
        0
    }
    extern "C" fn flat(_: u32) -> u8 {
        0
    }
    extern "C" fn sea_level(_: u32) -> i32 {
        0
    }
    extern "C" fn untouched(_: u32) {}
    extern "C" fn map_max() -> u32 {
        63
    }
    extern "C" fn no_towns() -> usize {
        0
    }
    extern "C" fn one_town() -> usize {
        1
    }
    extern "C" fn first_town(from: u32) -> u32 {
        if from == 0 { 0 } else { u32::MAX }
    }
    extern "C" fn no_next_town(_: u32) -> u32 {
        u32::MAX
    }
    extern "C" fn town_owner(_: *const TownHandle) -> *mut State {
        with(|w| w.owner_reads += 1);
        owner()
    }
    /// `town_owner` for the house resolver of an animation callback, which the fixture's read
    /// counts, written for the entries under test, leave out.
    extern "C" fn resolver_town_owner(_: *const TownHandle) -> *mut State {
        owner()
    }
    extern "C" fn no_stations() -> usize {
        0
    }
    extern "C" fn second_tick() -> u64 {
        1
    }
    extern "C" fn road_at_centre(tile: u32, _: u8, _: bool) -> u8 {
        u8::from(tile == 2080)
    }

    thread_local! {
        static LANDSCAPE_TABLE: Cell<*const crate::landscape_cmd::LandscapeServices> =
            const { Cell::new(ptr::null()) };
        static SHARED_TABLE: Cell<*const Services> = const { Cell::new(ptr::null()) };
        /// Whether the clear being recorded executed `DoClearSquare`.
        static CLEARED_SQUARE: Cell<bool> = const { Cell::new(false) };
        /// Whether the next cost write is to the landscape command's new scratch result.
        static NEXT_IS_HANDLER_RESULT: Cell<bool> = const { Cell::new(false) };
        static CATCHMENT_TABLE: Cell<*const crate::station::CatchmentServices> =
            const { Cell::new(ptr::null()) };
        static WATER_TABLE: Cell<*const crate::water::WaterServices> = const { Cell::new(ptr::null()) };
        static REGIONS: Cell<*mut crate::water_regions::Regions> = const { Cell::new(ptr::null_mut()) };
    }
    /// The synthetic map has no docking tiles and no water neighbours.
    extern "C" fn make_clear(tile: u32, _: crate::clear_map::ClearGround, _: u32) {
        with(|w| w.square_clears += 1);
        with(|w| w.presentation.push(Presentation::ClearSquare(tile)));
    }
    extern "C" fn water_services() -> *const crate::water::WaterServices {
        WATER_TABLE.get()
    }
    extern "C" fn water_regions() -> *mut crate::water_regions::Regions {
        REGIONS.get()
    }
    extern "C" fn station_catchment() -> *const crate::station::CatchmentServices {
        CATCHMENT_TABLE.get()
    }
    extern "C" fn landscape_commands() -> *const crate::landscape_cmd::LandscapeServices {
        LANDSCAPE_TABLE.get()
    }
    /// The fixture's tables live for the test process; its tests hold `&'static` chains, as the
    /// native facades do.
    fn leak<T>(table: T) -> &'static T {
        Box::leak(Box::new(table))
    }

    /// The fixture's 64x64 map: flat, empty clear ground, installed for this thread from
    /// mutable pointers, since the fixture writes its centre road into it.
    fn fixture_map() -> (
        Vec<crate::map_func::BaseTileLayout>,
        Vec<crate::map_func::ExtendedTileLayout>,
    ) {
        let mut base: Vec<_> = (0..4096)
            .map(|_| crate::map_func::BaseTileLayout {
                kind: 0,
                height: 0,
                m2: 0,
                m1: 0,
                m3: 0,
                m4: 0,
                m5: 0,
            })
            .collect();
        let mut extended: Vec<_> = (0..4096)
            .map(|_| crate::map_func::ExtendedTileLayout {
                m6: 0,
                m7: 0,
                m8: 0,
            })
            .collect();
        crate::map_func::fixture::set(
            crate::map_func::TileTypeAllocation {
                base: base.as_mut_ptr().cast_const(),
                extended: extended.as_mut_ptr().cast_const(),
                count: 4096,
                assertions: true,
            },
            6,
        );

        (base, extended)
    }

    /// The fixture's town: 5 house IDs, 2 classes, centred on tile 2080 with radii of 100.
    fn fixture_owner() -> *mut State {
        let mut owner = Box::new(State::default());
        owner.id_counts = vec![0; 5];
        owner.class_counts = vec![0; 2];
        owner.simulation.xy = 2080;
        owner.simulation.radius = [100; 5];
        let owner = Box::into_raw(owner);
        OWNER.set(owner);
        WORLD.with(|w| {
            *w.borrow_mut() = World {
                company: 7,
                house_count: 1,
                ..World::default()
            }
        });

        owner
    }

    /// The fixture's water services: no docking or water neighbours; square clears counted.
    fn install_water(regions: *mut crate::water_regions::Regions) {
        REGIONS.set(regions);
        let mut clear_ground = CLEAR_GROUND;
        clear_ground.make_clear = make_clear;
        let mut water = crate::water::fixture();
        water.clear = leak(clear_ground);
        water.water_regions = water_regions;
        WATER_TABLE.set(leak(water));
    }

    /// `OpenTTDFixtureSharedServices` with the fixture's overrides: flat, empty ground without
    /// roads, depots, bridges or stations, and no town yet.
    fn fixture_services() -> *mut Services {
        let mut services = crate::services::fixture(ptr::null_mut(), random);
        services.company_human = human;
        // Town roads and level crossings are disabled; growth uses the normal rate.
        services.settings = leak(crate::settings_type::SettingAddresses {
            allow_town_roads: leak(false),
            town_growth_rate: leak(2),
            allow_town_level_crossings: leak(false),
            population_in_label: LABEL.with(Cell::as_ptr),
            ..crate::settings_type::SettingAddresses::NULL
        });
        services.town_by_id = no_town_shell;

        services.road_bits = no_road_bits;
        services.tile_slope = flat;
        let mut movement_world = SHARED;
        movement_world.map = crate::map_func::fixture::statics();
        let mut movement = MOVEMENT;
        movement.shared = leak(movement_world);
        services.movement = leak(movement);
        services.tile_max_z = sea_level;
        services.tile_z = sea_level;
        services.mark_dirty = untouched;
        services.water_services = water_services;
        services.type_availability = road_types;
        services.station_catchment = station_catchment;
        services.map = crate::map_func::fixture::statics();
        services.map_max_x = map_max;
        services.map_max_y = map_max;
        services.town_count = no_towns;
        services.town_next_id = next_town;
        services.tile_valid = yes_tile;
        services.town_owner_by_id = town_owner_by_id;
        let services = Box::into_raw(Box::new(services));
        SHARED_TABLE.set(services);
        // No stations exist, so placed houses find no nearby station.
        let mut catchment = CATCHMENT;
        catchment.shared = services;
        catchment.station_count = no_stations;
        CATCHMENT_TABLE.set(leak(catchment));

        services
    }

    /// `GetRoadTypeInfo(rt)`: one stand-in road type, whose flags are empty.
    extern "C" fn road_type_info(
        _: crate::road_type::RoadType,
    ) -> *const crate::road::RoadTypeInfo {
        std::ptr::NonNull::dangling().as_ptr()
    }
    extern "C" fn no_road_type_flags(
        _: *const crate::road::RoadTypeInfo,
    ) -> crate::road::RoadTypeFlags {
        crate::road::RoadTypeFlags::from_base(0)
    }
    extern "C" fn road_types() -> *const crate::type_availability::Services {
        leak(crate::type_availability::Services {
            road_info: road_type_info,
            road_flags: no_road_type_flags,
            ..crate::test_tables::TYPE_AVAILABILITY
        })
    }

    /// The fixture's leaves, with the house services the rebuild and `CmdPlaceHouse` reach.
    fn fixture_leaves(services: *const Services) -> &'static Leaves {
        let mut costs = COMMAND_COSTS;
        costs.construct = construct;
        costs.destroy = destroy;
        costs.expense_money = expense_money;
        costs.add = add;
        costs.money = money;
        costs.zero = zero;
        costs.error = error;
        costs.success = success;
        let costs = leak(costs);
        let mut owners = TILE_OWNERS;
        owners.shared = services;
        let mut tiles = LANDSCAPE_TILES;
        tiles.owners = leak(owners);
        // SAFETY: Read once, before any later override; the copy keeps the setup's services.
        let mut landscape_world = unsafe { services.read() };
        landscape_world.mark_dirty = landscape_mark_dirty;
        let landscape_world = leak(landscape_world);
        // `Do` reads the map through the command table's shared table, as the landscape owner
        // reads it through its own: both are the one native shared table.
        let mut commands = COMMANDS;
        commands.landscape_commands = landscape_commands;
        commands.shared = landscape_world;
        let commands = leak(commands);
        let mut landscape = LANDSCAPE;
        landscape.shared = landscape_world;
        landscape.costs = leak(crate::services::CommandCostServices {
            construct: landscape_construct,
            expense_money: landscape_expense_money,
            add: landscape_add,
            ..*costs
        });
        landscape.commands = commands;
        landscape.tile_procs = leak(tiles);
        LANDSCAPE_TABLE.set(leak(landscape));
        crate::window_func::testing::take();
        crate::window_func::testing::observe(Some(window_call));
        let mut houses = HOUSES;
        houses.cost = costs;
        houses.commands = commands;
        houses.authority = leak(AuthorityServices {
            bulldozer: unreachable0,
            town_index,
        });
        houses.entry = house_entry;
        houses.loop_tile = loop_tile;
        houses.house_type = house_type;
        houses.completed = completed;
        houses.town = house_town;
        houses.loop_spec = loop_spec;
        houses.cargogen_mode = cargogen_mode;
        houses.place_houses = place_houses;
        let mut leaves = TOWN_LEAVES;
        leaves.shared = services;
        leaves.map_log_x = map_log_x;
        leaves.environment.editor = no;
        leaves.environment.freeform_edges = no;
        leaves.climate = zero_byte;
        leaves.house_availability = house_availability;
        leaves.house_placement = house_placement;
        leaves.house_population = house_population;
        leaves.house_flags = house_flags;
        leaves.house_extra_flags = house_extra_flags;
        leaves.house_callbacks = house_callbacks;
        leaves.road_info = road_info;
        leaves.dirty_authority = dirty;
        leaves.dirty_town = dirty;
        leaves.terraform_price = terraform_price;
        leaves.set_road_town = set_road_town;
        leaves.exchange_company = exchange_company;
        leaves.house_class = house_class;
        leaves.make_house = make_house;
        leaves.update_virt = update_virt;
        leaves.house_count = house_count;
        leaves.build_bridge = no_bridge;
        leaves.build_tunnel = no_tunnel;
        leaves.assert_clear_house = assert_clear_house;
        leaves.houses = leak(houses);
        leak(leaves)
    }

    /// The fixture's resolver and animation tables, installed like the native scopes; returns the
    /// previous tables.
    fn install_callbacks(
        services: *mut Services,
        leaves: *const Leaves,
    ) -> (
        *const resolver::ResolverServices,
        *const crate::animated_tile::Services,
    ) {
        let mut callbacks = resolver::TEST_TABLE;
        callbacks.shared = services;
        callbacks.towns = leaves;
        callbacks.spec_house = spec_house;
        if !services.is_null() {
            // SAFETY: The test's own services; no table reads them during this write.
            unsafe {
                (*services).sprite_groups = common;
                (*services).newgrf_specs =
                    crate::newgrf_specs::house_test_specs(house_grffile, house_group);
                (*services).house_spec_get = animation_spec;
            }
        }
        if !services.is_null() {
            // SAFETY: The test's own services, complete before this copy; the resolver reads
            // no member the checks later replace but `town_owner`, which the copy sets.
            callbacks.shared = ptr::from_ref(leak(Services {
                town_owner: resolver_town_owner,
                ..unsafe { services.read() }
            }))
            .cast_mut();
        }
        let mut animation = ANIMATION;
        animation.shared = services;
        // Both tables are leaked, so they outlive their installation.
        (
            resolver::exchange(leak(callbacks)),
            crate::animated_tile::exchange(leak(animation)),
        )
    }

    /// Holds the tables `install_callbacks` replaced and restores them when dropped, so
    /// neither registry names a fixture table, whose shared table holds the test thread's
    /// map statics, once the test ends by return or by panic.
    struct RestoreCallbacks(
        *const resolver::ResolverServices,
        *const crate::animated_tile::Services,
    );
    impl Drop for RestoreCallbacks {
        fn drop(&mut self) {
            // The tables `install_callbacks` replaced, installed again.
            resolver::exchange(self.0);
            crate::animated_tile::exchange(self.1);
        }
    }

    /// A test that panics after `install_callbacks` leaves the registries' previous tables.
    #[test]
    fn a_panic_after_install_callbacks_restores_the_registries() {
        const AFTER_INSTALL: &str = "a failed check after install_callbacks";
        let _guard = super::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let installed = || {
            // Serialized by the lock; each table is put back as it was read.
            let r = resolver::exchange(ptr::null());
            resolver::exchange(r);
            let a = crate::animated_tile::exchange(ptr::null());
            crate::animated_tile::exchange(a);
            (r, a)
        };
        // Seed distinct live predecessors, so restoring differs from clearing; the outer
        // guard puts the process's own tables back after the seeds.
        let seeds: (
            *const resolver::ResolverServices,
            *const crate::animated_tile::Services,
        ) = (leak(resolver::TEST_TABLE), leak(ANIMATION));
        // Both seeds are leaked, so they outlive their installation.
        let _outer = RestoreCallbacks(
            resolver::exchange(seeds.0),
            crate::animated_tile::exchange(seeds.1),
        );
        assert_eq!(installed(), seeds);
        let during = std::cell::Cell::new((ptr::null(), ptr::null()));
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let (r, a) = install_callbacks(ptr::null_mut(), ptr::null());
            let _restore = RestoreCallbacks(r, a);
            during.set(installed());
            std::panic::panic_any(AFTER_INSTALL);
        }));
        let (r, a) = during.get();
        assert!(
            !r.is_null() && r != seeds.0,
            "install_callbacks replaced the resolver"
        );
        assert!(
            !a.is_null() && a != seeds.1,
            "install_callbacks replaced the animation"
        );
        let payload = unwound.expect_err("the test body unwinds");
        assert_eq!(payload.downcast_ref::<&str>(), Some(&AFTER_INSTALL));
        let (r, a) = installed();
        assert_eq!(r, seeds.0, "the resolver registry is restored");
        assert_eq!(a, seeds.1, "the animation registry is restored");
    }

    /// The fixture's checks after each expansion (`town_protocol.hpp` lines 301, 303 and 308).
    fn check_expansions(owner: *mut State, expand: impl Fn(u8)) {
        let counts = || with(|w| (w.roads, w.draws, w.company));

        // town_protocol.hpp:301: buildings only.
        expand(1);
        assert_eq!(counts(), (0, 0, 7), "buildings: roads, draws, company");
        // town_protocol.hpp:303: roads; the first road's execute failure still succeeds.
        expand(2);
        assert_eq!(counts(), (1, 1, 7), "roads: roads, draws, company");
        // town_protocol.hpp:308: expansion updates radii; restore the isolated setup. A failing
        // clear makes each of the 25 growth attempts clear 13 tiles, with no further draw.
        // SAFETY: The fixture's live owner; no borrow spans this write.
        unsafe { (*owner).simulation.radius = [100; 5] };
        with(|w| {
            w.clears = 0;
            w.clear_fails = true;
        });
        expand(2);
        assert_eq!(
            with(|w| (w.clears, w.company, w.draws)),
            (25 * 13, 7, 1),
            "failing clears: clears, company, draws"
        );
        with(|w| w.clear_fails = false);
    }

    /// A growing town rebuilds the expired house: one draw, clear, then `TryBuildTownHouse`
    /// (`town_protocol.hpp` lines 311 to 327).
    fn check_rebuilds(owner: *mut State, leaves: &Leaves, services: *const Services) {
        with(|w| w.presentation.clear());
        LABEL.set(false);
        let rebuild = move || {
            // SAFETY: The fixture's live owner; no borrow spans these writes.
            unsafe {
                (*owner).simulation.time_until_rebuild = 1;
                (*owner).simulation.num_houses += 1;
                (*owner).growth.flags |= 1;
            }
            with(|w| (w.owner_reads, w.map_reads) = (0, 0));
            // SAFETY: Live fixture tables and owner.
            unsafe { house::tile_loop(leaves, services, TileIndex::from_base(2080)) };
            assert_eq!(
                with(|w| (w.owner_reads, w.map_reads)),
                (1, 1),
                "rebuild: reads"
            );
        };
        with(|w| w.house_callback = true);
        // SAFETY: The fixture's live owner; no borrow spans this write.
        unsafe { (&mut (*owner).id_counts)[0] = u16::MAX };
        rebuild();
        assert_eq!(
            with(|w| (w.writes.len(), w.draws, w.company)),
            (0, 2, 7),
            "full house id: writes, draws, company"
        );
        // SAFETY: As above.
        assert_eq!(
            unsafe { (*owner).simulation.time_until_rebuild },
            0xCD + 192
        );
        // SAFETY: As above.
        unsafe {
            (&mut (*owner).id_counts)[0] = 0;
            (&mut (*owner).class_counts)[1] = u16::MAX;
        }
        with(|w| w.house_class = 1);
        rebuild();
        assert_eq!(
            with(|w| (w.writes.len(), w.draws)),
            (0, 3),
            "full class: writes, draws"
        );
        // SAFETY: As above.
        unsafe { (&mut (*owner).class_counts)[1] = 0 };
        with(|w| w.house_class = 0);
        rebuild();
        // SAFETY: As above.
        let (houses, flags) = unsafe { ((*owner).simulation.num_houses, (*owner).growth.flags) };
        assert_eq!(
            (houses, with(|w| (w.writes.len(), w.animations)), flags),
            (1, (1, 1), 0x88),
            "rebuilt: houses, (writes, animations), growth flags"
        );
        // Three house removals and the rebuilt house's clear of the cleared ground.
        assert_eq!(with(|w| w.square_clears), 4, "rebuilds: square clears");
        // Each rebuild clears the old house: `ChangePopulation` without `population_in_label`,
        // then `DoClearTownHouseHelper`'s square clear and inspect window deletion.
        let removal = [
            Presentation::Window(Effect::InvalidateWindowData(
                WindowClass::WC_TOWN_VIEW,
                WindowNumber::from_base(0),
                0,
                false,
            )),
            Presentation::Window(Effect::InvalidateWindowData(
                WindowClass::WC_TOWN_DIRECTORY,
                WindowNumber::from_base(0),
                1,
                false,
            )),
            Presentation::ClearSquare(2080),
            Presentation::Window(Effect::DeleteNewGRFInspectWindow(
                crate::newgrf::GrfSpecFeature::GSF_HOUSES,
                2080,
            )),
        ];
        assert_eq!(
            with(|w| std::mem::take(&mut w.presentation)),
            [
                &removal[..],
                &removal[..],
                &removal[..],
                // The rebuilt house's executed `CMD_LANDSCAPE_CLEAR` of the cleared ground:
                // `ClearTile_Clear`'s `DoClearSquare`.
                &[Presentation::ClearSquare(2080)][..],
            ]
            .concat(),
            "rebuilds: removal presentation"
        );
    }

    /// `CmdPlaceHouse` executes a completed, protected 2x2 house through `BuildTownHouse`
    /// (`town_protocol.hpp` lines 328 to 346).
    fn check_placement(owner: *mut State, leaves: &Leaves, services: *mut Services) {
        with(|w| w.presentation.clear());
        LABEL.set(true);
        with(|w| {
            w.placing = true;
            w.writes.clear();
            w.house_callback = false;
            w.clears = 0;
            w.animations = 0;
            w.house_count = 5;
        });
        let mut cost = false;
        // SAFETY: The test's own services; no table reads them during these writes.
        unsafe {
            (*services).town_count = one_town;
            (*services).town_next_id = first_town;
            (*services).town_owner_by_id = town_owner_by_id;
            spatial::openttd_rust_town_rebuild_index(services);
            (*services).town_owner = town_owner;
        }
        with(|w| (w.owner_reads, w.map_reads) = (0, 0));
        // SAFETY: Live fixture tables, owner and cost.
        unsafe {
            house::openttd_rust_house_place(
                leaves,
                services,
                (&raw mut cost).cast(),
                1,
                2080,
                1,
                true,
                false,
            );
        }
        // One owner read for the placed house's town, and four by `ClosestTownFromTile`'s
        // nearest-town search over the one town's position: `Town::Get(id)` through the one
        // binding of `OpenTTDTownOwnerByID`, which the fixture counts.
        assert_eq!(
            with(|w| (w.owner_reads, w.map_reads)),
            (5, 1),
            "placement: reads"
        );
        assert_eq!(
            (cost, with(|w| (w.landscape_clears, w.clears, w.animations))),
            (true, (4, 4, 4)),
            "placement: success, (landscape clears, clears, animations)"
        );
        let writes = with(|w| w.writes.iter().map(|w| (w[0], w[2])).collect::<Vec<_>>());
        assert_eq!(
            writes,
            [(2080, 1), (2144, 2), (2081, 3), (2145, 4)],
            "placement: (tile, house) writes"
        );
        // SAFETY: The fixture's live owner; no borrow spans these reads.
        let (houses, ids) = unsafe { ((*owner).simulation.num_houses, (*owner).id_counts.clone()) };
        assert_eq!(
            (with(|w| w.population), houses),
            (10, 2),
            "placement: population, houses"
        );
        // `ChangePopulation`'s presentation, with `population_in_label` set, then each
        // `ClearMakeHouseTile`'s executed `CMD_LANDSCAPE_CLEAR`: `ClearTile_Clear`'s
        // `DoClearSquare`.
        assert_eq!(
            with(|w| std::mem::take(&mut w.presentation)),
            [
                Presentation::Window(Effect::InvalidateWindowData(
                    WindowClass::WC_TOWN_VIEW,
                    WindowNumber::from_base(0),
                    0,
                    false
                )),
                Presentation::UpdateVirtCoord(town_shell()),
                Presentation::Window(Effect::InvalidateWindowData(
                    WindowClass::WC_TOWN_DIRECTORY,
                    WindowNumber::from_base(0),
                    1,
                    false
                )),
                Presentation::ClearSquare(2080),
                Presentation::ClearSquare(2144),
                Presentation::ClearSquare(2081),
                Presentation::ClearSquare(2145),
            ],
            "placement: ChangePopulation presentation"
        );
        assert_eq!(ids, [1; 5], "placement: house id counts");
    }

    /// A skipped builtin lift tick observes neither owner nor map (`town_protocol.hpp` lines 347
    /// to 352); the lift observation stays unreachable, so an eager read fails.
    fn check_skipped_lift(leaves: &Leaves, services: *mut Services) {
        // SAFETY: The test's own services; no table reads them during this write.
        unsafe { (*services).tick_counter = second_tick };
        with(|w| (w.owner_reads, w.map_reads) = (0, 0));
        // SAFETY: Live fixture tables and owner.
        unsafe { house::animate(leaves, services, TileIndex::from_base(2080)) };
        assert_eq!(
            with(|w| (w.owner_reads, w.map_reads)),
            (0, 0),
            "skipped lift: reads"
        );
    }

    /// D1 observation 4 (`town_protocol.hpp` lines 353 to 361): ordinary growth binds its town
    /// before walking the road; construction triggers reuse that context rather than resolve the
    /// owner again.
    fn check_bound_growth(services: *mut Services, expand: impl Fn(u8)) {
        // SAFETY: The test's own services; no table reads them during these writes.
        unsafe {
            (*services).road_bits = road_at_centre;
        }
        // The centre road of road type 0 the services report is also in the map the in-place
        // road readers see: `MP_ROAD`, `RoadTileType::Normal` and road type 0 in m4.
        // SAFETY: As above.
        let world = crate::map_func::World::new(unsafe { &*services });
        let _ = world.types.set_kind(
            TileIndex::from_base(2080),
            crate::tile_type::TileType::MP_ROAD.to_underlying() << 4,
        );
        let _ = world.types.set_m4(TileIndex::from_base(2080), 0);
        with(|w| {
            w.writes.clear();
            w.animations = 0;
            w.house_count = 1;
            (w.owner_reads, w.map_reads) = (0, 0);
        });
        expand(1);
        assert_eq!(
            with(|w| (w.writes.len(), w.animations, w.owner_reads, w.map_reads)),
            (1, 1, 1, 1),
            "bound growth: writes, animations, owner reads, map reads"
        );
    }

    #[test]
    fn protocol_matches_fixture_checks() {
        let _temp_store = crate::newgrf_spritegroup::temp_store_lock();
        let _guard = super::tests::GLOBAL_LOCK.lock().unwrap();
        // Commands the protocol reaches run nested, without the top-level money steps.
        crate::command::openttd_rust_command_enter();
        // Process-wide registry scalar serialized by the lock.
        let saved_mask = crate::type_registry::exchange_roadtypes_road(RoadTypes::EMPTY);
        let saved_year = crate::timer_game_common::calendar_year();
        let saved_date = crate::timer_game_common::calendar_date();
        crate::timer_game_common::set_calendar_year(
            crate::timer_game_calendar::CalendarYear::from_base(1950),
        );
        crate::timer_game_common::set_calendar_date(
            crate::timer_game_calendar::CalendarDate::from_base(0),
        );
        // Preserve the process-wide game counters around the isolated fixture.
        // SAFETY: Serialized by the lock; no view of the counters is live.
        let saved_counts = unsafe {
            let counts = &mut *BUILDING_COUNTS.get();
            let saved = (counts.ids.clone(), counts.classes.clone());
            counts.ids.resize(saved.0.len().max(5), 0);
            counts.classes.resize(saved.1.len().max(2), 0);
            saved
        };
        // The tile arrays stay allocated until the test ends.
        let _map = fixture_map();
        let owner = fixture_owner();
        let regions = Box::into_raw(Box::new(crate::water_regions::Regions::new(64, 64)));
        install_water(regions);
        let services = fixture_services();
        let leaves = fixture_leaves(services);
        let (resolver, animation) = install_callbacks(services, leaves);
        let restore = RestoreCallbacks(resolver, animation);
        let expand = |modes: u8| {
            let mut engine = engine(leaves, services);
            engine.build_road = build_road;
            let t = TownID::from_base(0);
            engine
                .bind(t)
                .expand_town(t, 1, TownExpandModes::from_base(modes));
        };

        check_expansions(owner, expand);
        unmake_houses();
        check_rebuilds(owner, leaves, services);
        unmake_houses();
        check_placement(owner, leaves, services);
        unmake_houses();
        check_skipped_lift(leaves, services);
        unmake_houses();
        check_bound_growth(services, expand);
        unmake_houses();

        drop(restore);
        // SAFETY: Serialized by the lock; the fixture's tables are restored or unused hereafter.
        unsafe {
            let counts = &mut *BUILDING_COUNTS.get();
            (counts.ids, counts.classes) = saved_counts;
            (*services).town_count = no_towns;
            (*services).town_next_id = no_next_town;
            spatial::openttd_rust_town_rebuild_index(services);
            drop(Box::from_raw(regions));
        }
        crate::type_registry::exchange_roadtypes_road(saved_mask);
        crate::timer_game_common::set_calendar_year(saved_year);
        crate::timer_game_common::set_calendar_date(saved_date);
        crate::command::openttd_rust_command_leave();
        OWNER.set(ptr::null_mut());
        // SAFETY: Created by `fixture_owner`; no table or index refers to it any more.
        drop(unsafe { Box::from_raw(owner) });
    }
}
