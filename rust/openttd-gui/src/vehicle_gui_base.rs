/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What the different vehicle list GUIs share (`vehicle_gui_base.h`, with its bodies from
//! `vehicle_gui.cpp`): the list of vehicles and its groups, the orders of both, the filter by cargo,
//! the menus, and the drawing. A window holds a [`BaseVehicleListWindow`] and passes itself and the ID
//! of its scrollbar.
//!
//! The original's groups point into its list of vehicles. Here the list has IDs, and a group is a
//! range of it. Both stand in one cell, since whatever rebuilds one rebuilds the other.
//!
//! # Safety
//! The statics of this module are read and written on the thread that holds the game state alone,
//! by one load or store or by a borrow that ends before any other call.

use crate::dropdown::{show_drop_down_list, show_drop_down_menu};
use crate::vehicle_gui::{
    VehicleDraw, draw_vehicle_image, get_vehicle_height, integer, parts_of_consist,
    show_cargo_icon_overlay, signed,
};
use openttd_core::strings_type::TextDirection;
use openttd_kernels::cargo_type::{CargoFilterCriteria, CargoType, CargoTypes, EMPTY_CARGO_ARRAY};
use openttd_kernels::cargotype::{CargoClass, CargoClasses, is_cargo_in_class};
use openttd_kernels::gfx_type::{FontSize, SpriteID, TextColour};
use openttd_kernels::group_type::GroupID;
use openttd_kernels::gui_api::{
    CalendarTime, CmdAddVehicleGroup, CmdMassStartStopVehicle, CmdSendVehicleToDepot,
    CommandCallback, DepotCommandFlag, DepotCommandFlags, Dimension, DropDownList, DropDownOptions,
    EconomyDate, EngineImageType, GUIList, GameState, Listing, OrderListRef, PAL_NONE,
    PostedCommand, Rect, RectPadding, SPR_PROFIT_LOT, SPR_PROFIT_NA, SPR_PROFIT_NEGATIVE,
    SPR_PROFIT_SOME, SPR_WARNING_SIGN, SortButtonState, TextStyle, VehicleFlag, VehicleID,
    VehicleRef, VehicleType, WidgetID, WidgetSize, WindowCell, WindowRef, cargo_spec_get,
    clamp_to_i32, debug, draw_sprite, draw_string, first_shared, generate_vehicle_sort_list,
    get_height, get_largest_cargo_icon_size, get_param_max_digits, get_sprite_size, get_string,
    get_string_bounding_box, get_string_id_bounding_box, get_string_list_width, gui_zoom,
    iterate_sorted_cargo_specs, make_drop_down_list_divider_item, make_drop_down_list_icon_item,
    make_drop_down_list_string_item, maxdim, order_list, scale_gui_trad, settings_client,
    sort_button_width, str_natural_compare, using_wallclock_units, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::order_type::{OrderType, VehicleOrderID};
use openttd_kernels::services_assert::{native_assert, not_reached};
use openttd_kernels::station_type::StationID;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::table::strings::{
    STR_CARGO_TYPE_FILTER_ALL, STR_CARGO_TYPE_FILTER_FREIGHT, STR_CARGO_TYPE_FILTER_NONE,
    STR_GROUP_ADD_SHARED_VEHICLE, STR_GROUP_BY_NONE, STR_GROUP_BY_SHARED_ORDERS, STR_GROUP_NAME,
    STR_GROUP_REMOVE_ALL_VEHICLES, STR_JUST_COMMA, STR_JUST_LEFT_ARROW, STR_JUST_RIGHT_ARROW,
    STR_SORT_BY_AGE, STR_SORT_BY_AVERAGE_PROFIT_LAST_PERIOD, STR_SORT_BY_AVERAGE_PROFIT_LAST_YEAR,
    STR_SORT_BY_AVERAGE_PROFIT_THIS_PERIOD, STR_SORT_BY_AVERAGE_PROFIT_THIS_YEAR,
    STR_SORT_BY_LENGTH, STR_SORT_BY_LIFE_TIME, STR_SORT_BY_MAX_SPEED, STR_SORT_BY_MODEL,
    STR_SORT_BY_NAME, STR_SORT_BY_NUM_VEHICLES, STR_SORT_BY_NUMBER, STR_SORT_BY_PROFIT_LAST_PERIOD,
    STR_SORT_BY_PROFIT_LAST_YEAR, STR_SORT_BY_PROFIT_THIS_PERIOD, STR_SORT_BY_PROFIT_THIS_YEAR,
    STR_SORT_BY_RELIABILITY, STR_SORT_BY_TIMETABLE_DELAY, STR_SORT_BY_TOTAL_CAPACITY_PER_CARGOTYPE,
    STR_SORT_BY_TOTAL_PROFIT_LAST_PERIOD, STR_SORT_BY_TOTAL_PROFIT_LAST_YEAR,
    STR_SORT_BY_TOTAL_PROFIT_THIS_PERIOD, STR_SORT_BY_TOTAL_PROFIT_THIS_YEAR, STR_SORT_BY_VALUE,
    STR_STATION_NAME, STR_VEHICLE_LIST_CARGO, STR_VEHICLE_LIST_CREATE_GROUP,
    STR_VEHICLE_LIST_NAME_AND_CARGO, STR_VEHICLE_LIST_PROFIT_THIS_PERIOD_LAST_PERIOD,
    STR_VEHICLE_LIST_PROFIT_THIS_YEAR_LAST_YEAR, STR_VEHICLE_LIST_REPLACE_VEHICLES,
    STR_VEHICLE_LIST_SEND_AIRCRAFT_TO_HANGAR, STR_VEHICLE_LIST_SEND_FOR_SERVICING,
    STR_VEHICLE_LIST_SEND_ROAD_VEHICLE_TO_DEPOT, STR_VEHICLE_LIST_SEND_SHIP_TO_DEPOT,
    STR_VEHICLE_LIST_SEND_TRAIN_TO_DEPOT, STR_VEHICLE_NAME,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::vehicle_func::{
    VEHICLE_PROFIT_MIN_AGE, VEHICLE_PROFIT_THRESHOLD, get_cmd_send_to_depot_msg,
};
use openttd_kernels::vehiclelist::{VehicleListIdentifier, VehicleListType};
use std::cell::Cell;
use std::ops::Range;

/// `BaseVehicleListWindow::GroupBy`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GroupBy(u8);

impl GroupBy {
    pub(crate) const GB_NONE: Self = Self(0);
    pub(crate) const GB_SHARED_ORDERS: Self = Self(1);
    const GB_END: Self = Self(2);

    /// The grouping at a place of the menu `VEHICLE_GROUP_BY_NAMES`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the original's static_cast<GroupBy>(index)"
    )]
    const fn from_index(index: i32) -> Self {
        Self(index as u8)
    }

    /// The value of the original's enumerator.
    const fn to_underlying(self) -> u8 {
        self.0
    }

    /// The place of the grouping in a table or a menu.
    pub(crate) fn index(self) -> usize {
        self.0.into()
    }
}

/// `BaseVehicleListWindow::ActionDropdownItem`: what the menu of actions gives back.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ActionDropdownItem(u8);

impl ActionDropdownItem {
    pub(crate) const ADI_REPLACE: Self = Self(0);
    pub(crate) const ADI_SERVICE: Self = Self(1);
    pub(crate) const ADI_DEPOT: Self = Self(2);
    pub(crate) const ADI_ADD_SHARED: Self = Self(3);
    pub(crate) const ADI_REMOVE_ALL: Self = Self(4);
    pub(crate) const ADI_CREATE_GROUP: Self = Self(5);

    /// The item whose value the menu gives back.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`index` is the value of an item that `BuildActionDropdownList` made"
    )]
    pub(crate) const fn from_index(index: i32) -> Self {
        Self(index as u8)
    }
}

/// The number of vehicle types that a company can build.
const TYPES: usize = VehicleType::VEH_COMPANY_END.to_underlying() as usize;
/// The number of types of vehicle lists.
const LIST_TYPES: usize = VehicleListType::VLT_END.to_underlying() as usize;

/// `_grouping`: how the lists of each type and vehicle type were grouped last.
static GROUPING: GameState<[[GroupBy; TYPES]; LIST_TYPES]> =
    GameState::new([[GroupBy::GB_NONE; TYPES]; LIST_TYPES]);

/// How a list is sorted that nobody has sorted otherwise.
const DEFAULT_LISTING: Listing = Listing {
    order: false,
    criteria: 0,
};

/// `_sorting`: how the lists of each grouping and vehicle type were sorted last. The original's
/// `struct Sorting` has a member for each vehicle type.
static SORTING: GameState<[[Listing; TYPES]; GroupBy::GB_END.0 as usize]> =
    GameState::new([[DEFAULT_LISTING; TYPES]; GroupBy::GB_END.0 as usize]);

/// The entry of `_grouping` for a type of list and a vehicle type.
#[expect(unsafe_code, reason = "addresses an element of the module's static")]
fn grouping_entry(r#type: VehicleListType, vtype: VehicleType) -> *mut GroupBy {
    let list = usize::from(r#type.to_underlying());
    let vehicle = usize::from(vtype.to_underlying());
    native_assert!(list < LIST_TYPES && vehicle < TYPES);
    // SAFETY: Both places are within the array.
    unsafe { &raw mut (*GROUPING.get())[list][vehicle] }
}

/// The entry of `_sorting` for a grouping and a vehicle type.
#[expect(unsafe_code, reason = "addresses an element of the module's static")]
fn sorting_entry(grouping: GroupBy, vtype: VehicleType) -> *mut Listing {
    // Set up sorting. Make the window-specific sorting point to the correct global SORTING entry so
    // we are freed from having conditionals during window operation
    let vehicle = usize::from(vtype.to_underlying());
    if vehicle >= TYPES {
        not_reached();
    }
    native_assert!(grouping.0 < GroupBy::GB_END.0);
    // SAFETY: Both places are within the array.
    unsafe { &raw mut (*SORTING.get())[grouping.index()][vehicle] }
}

/// `InitializeGUI`: forget how the lists were grouped and sorted.
#[expect(unsafe_code, reason = "stores to the module's statics")]
pub(crate) fn initialize_gui() {
    // SAFETY: The module's contract.
    unsafe {
        *GROUPING.get() = [[GroupBy::GB_NONE; TYPES]; LIST_TYPES];
        *SORTING.get() = [[DEFAULT_LISTING; TYPES]; GroupBy::GB_END.0 as usize];
    }
}

// The orders of a list of vehicles

/// `VehicleIndividualSortFunction`: whether the first vehicle comes before the second.
type VehicleIndividualSortFunction = fn(VehicleRef, VehicleRef) -> bool;

/// `(r != 0) ? r < 0 : VehicleNumberSorter(a, b)`.
fn before(r: i32, a: VehicleRef, b: VehicleRef) -> bool {
    if r == 0 {
        vehicle_number_sorter(a, b)
    } else {
        r < 0
    }
}

/// `VehicleNumberSorter`: sort vehicles by their number
pub(crate) fn vehicle_number_sorter(a: VehicleRef, b: VehicleRef) -> bool {
    a.unitnumber() < b.unitnumber()
}

/// `_last_vehicle`: cached values for [`vehicle_name_sorter`] to spare many `GetString()` calls, by
/// the address of the C++ `Vehicle`, 0 for none.
static LAST_VEHICLE: GameState<[usize; 2]> = GameState::new([0; 2]);
/// `last_name` of `VehicleNameSorter`: the names of those vehicles.
static LAST_NAME: GameState<[Vec<u8>; 2]> = GameState::new([const { Vec::new() }; 2]);

/// Set both elements of [`LAST_VEHICLE`] to none.
#[expect(unsafe_code, reason = "one store to this module's variable")]
fn invalidate_name_cache() {
    // SAFETY: The module's contract.
    unsafe { LAST_VEHICLE.get().write([0; 2]) };
}

/// Cache the name of the vehicle on one side of a comparison, unless the cache has it.
#[expect(unsafe_code, reason = "loads and stores of this module's variables")]
fn cache_name(side: usize, v: VehicleRef) {
    // SAFETY: The module's contract: this copies the array.
    let mut last_vehicle = unsafe { LAST_VEHICLE.get().read() };
    if v.shell_address() == last_vehicle[side] {
        return;
    }
    last_vehicle[side] = v.shell_address();
    // SAFETY: As above.
    unsafe { LAST_VEHICLE.get().write(last_vehicle) };
    let name = get_string(STR_VEHICLE_NAME, [integer(v.index().base())]);
    // SAFETY: As above; the borrow ends with the assignment.
    unsafe { (*LAST_NAME.get())[side] = name };
}

/// `VehicleNameSorter`: sort vehicles by their name
#[expect(unsafe_code, reason = "a borrow of this module's variable")]
fn vehicle_name_sorter(a: VehicleRef, b: VehicleRef) -> bool {
    cache_name(0, a);
    cache_name(1, b);

    // SAFETY: The module's contract: the comparison reads the names alone.
    let [name_a, name_b] = unsafe { &*LAST_NAME.get() };
    before(str_natural_compare(name_a, name_b, false), a, b) // Sort by name (natural sorting).
}

/// `VehicleAgeSorter`: sort vehicles by their age
fn vehicle_age_sorter(a: VehicleRef, b: VehicleRef) -> bool {
    before(a.age().base().wrapping_sub(b.age().base()), a, b)
}

/// `VehicleProfitThisYearSorter`: sort vehicles by this year profit
fn vehicle_profit_this_year_sorter(a: VehicleRef, b: VehicleRef) -> bool {
    let profit = VehicleRef::get_display_profit_this_year;
    before(clamp_to_i32(profit(a).saturating_sub(profit(b))), a, b)
}

/// `VehicleProfitLastYearSorter`: sort vehicles by last year profit
fn vehicle_profit_last_year_sorter(a: VehicleRef, b: VehicleRef) -> bool {
    let profit = VehicleRef::get_display_profit_last_year;
    before(clamp_to_i32(profit(a).saturating_sub(profit(b))), a, b)
}

/// `VehicleCargoSorter`: sort vehicles by their cargo
fn vehicle_cargo_sorter(a: VehicleRef, b: VehicleRef) -> bool {
    let mut diff = EMPTY_CARGO_ARRAY;

    // Append the cargo of the connected waggons
    for v in parts_of_consist(a) {
        let amount = &mut diff[usize::from(v.cargo_type().base())];
        *amount = amount.wrapping_add(v.cargo_cap().into());
    }
    for v in parts_of_consist(b) {
        let amount = &mut diff[usize::from(v.cargo_type().base())];
        *amount = amount.wrapping_sub(v.cargo_cap().into());
    }

    let first = diff.into_iter().find(|&d| d != 0);
    before(first.unwrap_or(0).cast_signed(), a, b)
}

/// `VehicleReliabilitySorter`: sort vehicles by their reliability
fn vehicle_reliability_sorter(a: VehicleRef, b: VehicleRef) -> bool {
    before(
        i32::from(a.reliability()) - i32::from(b.reliability()),
        a,
        b,
    )
}

/// `VehicleMaxSpeedSorter`: sort vehicles by their max speed
fn vehicle_max_speed_sorter(a: VehicleRef, b: VehicleRef) -> bool {
    let speed = |v: VehicleRef| i32::from(v.cached_max_speed());
    before(speed(a) - speed(b), a, b)
}

/// `VehicleModelSorter`: sort vehicles by model
fn vehicle_model_sorter(a: VehicleRef, b: VehicleRef) -> bool {
    let model = |v: VehicleRef| i32::from(v.engine_type().base());
    before(model(a) - model(b), a, b)
}

/// `VehicleValueSorter`: sort vehicles by their value
fn vehicle_value_sorter(a: VehicleRef, b: VehicleRef) -> bool {
    let diff = parts_of_consist(a).fold(0_i64, |diff, u| diff.saturating_add(u.value()));
    let diff = parts_of_consist(b).fold(diff, |diff, u| diff.saturating_sub(u.value()));

    before(clamp_to_i32(diff), a, b)
}

/// `VehicleLengthSorter`: sort vehicles by their length
fn vehicle_length_sorter(a: VehicleRef, b: VehicleRef) -> bool {
    let length = |v: VehicleRef| i32::from(v.get_ground_vehicle_cache().cached_total_length());
    before(length(a) - length(b), a, b)
}

/// `VehicleTimeToLiveSorter`: sort vehicles by the time they can still live
fn vehicle_time_to_live_sorter(a: VehicleRef, b: VehicleRef) -> bool {
    let left = |v: VehicleRef| v.max_age().base().wrapping_sub(v.age().base());
    before(left(a).wrapping_sub(left(b)), a, b)
}

/// `VehicleTimetableDelaySorter`: sort vehicles by the timetable delay
fn vehicle_timetable_delay_sorter(a: VehicleRef, b: VehicleRef) -> bool {
    let delay = VehicleRef::lateness_counter;
    before(delay(a).wrapping_sub(delay(b)), a, b)
}

/// `vehicle_group_none_sorter_funcs`.
const VEHICLE_GROUP_NONE_SORTER_FUNCS: [VehicleIndividualSortFunction; 13] = [
    vehicle_number_sorter,
    vehicle_name_sorter,
    vehicle_age_sorter,
    vehicle_profit_this_year_sorter,
    vehicle_profit_last_year_sorter,
    vehicle_cargo_sorter,
    vehicle_reliability_sorter,
    vehicle_max_speed_sorter,
    vehicle_model_sorter,
    vehicle_value_sorter,
    vehicle_length_sorter,
    vehicle_time_to_live_sorter,
    vehicle_timetable_delay_sorter,
];

/// `vehicle_group_none_sorter_names_calendar`.
const VEHICLE_GROUP_NONE_SORTER_NAMES_CALENDAR: [StringID; 13] = [
    STR_SORT_BY_NUMBER,
    STR_SORT_BY_NAME,
    STR_SORT_BY_AGE,
    STR_SORT_BY_PROFIT_THIS_YEAR,
    STR_SORT_BY_PROFIT_LAST_YEAR,
    STR_SORT_BY_TOTAL_CAPACITY_PER_CARGOTYPE,
    STR_SORT_BY_RELIABILITY,
    STR_SORT_BY_MAX_SPEED,
    STR_SORT_BY_MODEL,
    STR_SORT_BY_VALUE,
    STR_SORT_BY_LENGTH,
    STR_SORT_BY_LIFE_TIME,
    STR_SORT_BY_TIMETABLE_DELAY,
];

/// `vehicle_group_none_sorter_names_wallclock`.
const VEHICLE_GROUP_NONE_SORTER_NAMES_WALLCLOCK: [StringID; 13] = [
    STR_SORT_BY_NUMBER,
    STR_SORT_BY_NAME,
    STR_SORT_BY_AGE,
    STR_SORT_BY_PROFIT_THIS_PERIOD,
    STR_SORT_BY_PROFIT_LAST_PERIOD,
    STR_SORT_BY_TOTAL_CAPACITY_PER_CARGOTYPE,
    STR_SORT_BY_RELIABILITY,
    STR_SORT_BY_MAX_SPEED,
    STR_SORT_BY_MODEL,
    STR_SORT_BY_VALUE,
    STR_SORT_BY_LENGTH,
    STR_SORT_BY_LIFE_TIME,
    STR_SORT_BY_TIMETABLE_DELAY,
];

/// `vehicle_group_shared_orders_sorter_names_calendar`.
const VEHICLE_GROUP_SHARED_ORDERS_SORTER_NAMES_CALENDAR: [StringID; 5] = [
    STR_SORT_BY_NUM_VEHICLES,
    STR_SORT_BY_TOTAL_PROFIT_THIS_YEAR,
    STR_SORT_BY_TOTAL_PROFIT_LAST_YEAR,
    STR_SORT_BY_AVERAGE_PROFIT_THIS_YEAR,
    STR_SORT_BY_AVERAGE_PROFIT_LAST_YEAR,
];

/// `vehicle_group_shared_orders_sorter_names_wallclock`.
const VEHICLE_GROUP_SHARED_ORDERS_SORTER_NAMES_WALLCLOCK: [StringID; 5] = [
    STR_SORT_BY_NUM_VEHICLES,
    STR_SORT_BY_TOTAL_PROFIT_THIS_PERIOD,
    STR_SORT_BY_TOTAL_PROFIT_LAST_PERIOD,
    STR_SORT_BY_AVERAGE_PROFIT_THIS_PERIOD,
    STR_SORT_BY_AVERAGE_PROFIT_LAST_PERIOD,
];

/// `vehicle_group_by_names`.
pub(crate) const VEHICLE_GROUP_BY_NAMES: [StringID; 2] =
    [STR_GROUP_BY_NONE, STR_GROUP_BY_SHARED_ORDERS];

/// `vehicle_depot_name`.
const VEHICLE_DEPOT_NAME: [StringID; TYPES] = [
    STR_VEHICLE_LIST_SEND_TRAIN_TO_DEPOT,
    STR_VEHICLE_LIST_SEND_ROAD_VEHICLE_TO_DEPOT,
    STR_VEHICLE_LIST_SEND_SHIP_TO_DEPOT,
    STR_VEHICLE_LIST_SEND_AIRCRAFT_TO_HANGAR,
];

// The groups of a list

/// `GUIVehicleGroup`: the places of the first vehicle of a group and of the one behind its last.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GUIVehicleGroup {
    vehicles_begin: usize,
    vehicles_end: usize,
}

impl GUIVehicleGroup {
    /// The IDs of the group's vehicles in the list that it was made from.
    fn of(self, vehicles: &[VehicleID]) -> &[VehicleID] {
        &vehicles[self.vehicles_begin..self.vehicles_end]
    }

    /// `NumVehicles`.
    const fn num_vehicles(self) -> usize {
        self.vehicles_end - self.vehicles_begin
    }

    /// `static_cast<uint>(NumVehicles())`, as a factor of money.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original's cast of NumVehicles to uint"
    )]
    fn factor(self) -> i64 {
        (self.num_vehicles() as u32).into()
    }

    /// The ID of the vehicle that `GetSingleVehicle` gives.
    fn single_vehicle_id(self, vehicles: &[VehicleID]) -> VehicleID {
        native_assert!(self.num_vehicles() == 1);
        vehicles[self.vehicles_begin]
    }

    /// `GetSingleVehicle`.
    fn get_single_vehicle(self, vehicles: &[VehicleID]) -> VehicleRef {
        VehicleRef::get(self.single_vehicle_id(vehicles))
    }

    /// The sum of an amount of each vehicle, which stops at the limits as `Money` does.
    fn sum(self, vehicles: &[VehicleID], amount: impl Fn(VehicleRef) -> i64) -> i64 {
        let vehicles = self.of(vehicles).iter();
        vehicles.fold(0, |acc, &v| acc.saturating_add(amount(VehicleRef::get(v))))
    }

    /// `GetDisplayProfitThisYear`.
    fn get_display_profit_this_year(self, vehicles: &[VehicleID]) -> i64 {
        self.sum(vehicles, VehicleRef::get_display_profit_this_year)
    }

    /// `GetDisplayProfitLastYear`.
    fn get_display_profit_last_year(self, vehicles: &[VehicleID]) -> i64 {
        self.sum(vehicles, VehicleRef::get_display_profit_last_year)
    }
}

/// `VehicleGroupSortFunction`: whether the first group of the list comes before the second.
type VehicleGroupSortFunction = fn(&[VehicleID], GUIVehicleGroup, GUIVehicleGroup) -> bool;

/// `VehicleGroupLengthSorter`: sort vehicle groups by the number of vehicles in the group
fn vehicle_group_length_sorter(
    _vehicles: &[VehicleID],
    a: GUIVehicleGroup,
    b: GUIVehicleGroup,
) -> bool {
    a.num_vehicles() < b.num_vehicles()
}

/// `VehicleGroupTotalProfitThisYearSorter`: sort vehicle groups by the total profit this year
fn vehicle_group_total_profit_this_year_sorter(
    vehicles: &[VehicleID],
    a: GUIVehicleGroup,
    b: GUIVehicleGroup,
) -> bool {
    a.get_display_profit_this_year(vehicles) < b.get_display_profit_this_year(vehicles)
}

/// `VehicleGroupTotalProfitLastYearSorter`: sort vehicle groups by the total profit last year
fn vehicle_group_total_profit_last_year_sorter(
    vehicles: &[VehicleID],
    a: GUIVehicleGroup,
    b: GUIVehicleGroup,
) -> bool {
    a.get_display_profit_last_year(vehicles) < b.get_display_profit_last_year(vehicles)
}

/// `VehicleGroupAverageProfitThisYearSorter`: sort vehicle groups by the average profit this year
fn vehicle_group_average_profit_this_year_sorter(
    vehicles: &[VehicleID],
    a: GUIVehicleGroup,
    b: GUIVehicleGroup,
) -> bool {
    let (profit_a, profit_b) = (
        a.get_display_profit_this_year(vehicles),
        b.get_display_profit_this_year(vehicles),
    );
    profit_a.saturating_mul(b.factor()) < profit_b.saturating_mul(a.factor())
}

/// `VehicleGroupAverageProfitLastYearSorter`: sort vehicle groups by the average profit last year
fn vehicle_group_average_profit_last_year_sorter(
    vehicles: &[VehicleID],
    a: GUIVehicleGroup,
    b: GUIVehicleGroup,
) -> bool {
    let (profit_a, profit_b) = (
        a.get_display_profit_last_year(vehicles),
        b.get_display_profit_last_year(vehicles),
    );
    profit_a.saturating_mul(b.factor()) < profit_b.saturating_mul(a.factor())
}

/// `vehicle_group_shared_orders_sorter_funcs`.
const VEHICLE_GROUP_SHARED_ORDERS_SORTER_FUNCS: [VehicleGroupSortFunction; 5] = [
    vehicle_group_length_sorter,
    vehicle_group_total_profit_this_year_sorter,
    vehicle_group_total_profit_last_year_sorter,
    vehicle_group_average_profit_this_year_sorter,
    vehicle_group_average_profit_last_year_sorter,
];

/// `GetVehicleSorterFuncs().size()`: how many orders a grouping has.
fn sorters(grouping: GroupBy) -> usize {
    match grouping {
        GroupBy::GB_NONE => VEHICLE_GROUP_NONE_SORTER_FUNCS.len(),
        GroupBy::GB_SHARED_ORDERS => VEHICLE_GROUP_SHARED_ORDERS_SORTER_FUNCS.len(),
        _ => not_reached(),
    }
}

/// `CountDigitsForAllocatingSpace`: get the number of digits of space required for the given number.
pub(crate) const fn count_digits_for_allocating_space(number: usize) -> u32 {
    if number >= 10000 {
        return 5;
    }
    if number >= 1000 {
        return 4;
    }
    if number >= 100 {
        return 3;
    }

    // When the smallest unit number is less than 10, it is
    // quite likely that it will expand to become more than
    // 10 quite soon.
    2
}

/// `CargoFilterSingle`: check whether a single vehicle should pass the filter for a cargo.
fn cargo_filter_single(v: VehicleRef, cargo_type: CargoType) -> bool {
    match cargo_type {
        CargoFilterCriteria::CF_ANY => true,
        CargoFilterCriteria::CF_NONE => parts_of_consist(v).all(|w| w.cargo_cap() == 0),
        CargoFilterCriteria::CF_FREIGHT => {
            let mut have_capacity = false;
            for w in parts_of_consist(v) {
                if w.cargo_cap() > 0 {
                    let passengers = CargoClasses::from_element(CargoClass::Passengers);
                    if is_cargo_in_class(w.cargo_type(), passengers) {
                        return false;
                    }
                    have_capacity = true;
                }
            }
            have_capacity
        }
        _ => parts_of_consist(v).any(|w| w.cargo_cap() > 0 && w.cargo_type() == cargo_type),
    }
}

/// The list and its groups.
struct Vehicles {
    /// `vehicles`: list of vehicles, into which `vehgroups` points.
    vehicles: Vec<VehicleID>,
    /// `vehgroups`: list of (groups of) vehicles.
    vehgroups: GUIList<GUIVehicleGroup>,
}

impl Vehicles {
    /// The groups of a new list, by the grouping. Returns the number that the width of the numbers
    /// goes by.
    fn build_groups(&mut self, grouping: GroupBy) -> usize {
        let Self {
            vehicles,
            vehgroups,
        } = self;
        vehgroups.clear();
        if grouping == GroupBy::GB_NONE {
            let mut max_unitnumber = 0;
            for (place, &v) in vehicles.iter().enumerate() {
                vehgroups.push(GUIVehicleGroup {
                    vehicles_begin: place,
                    vehicles_end: place + 1,
                });

                max_unitnumber = max_unitnumber.max(VehicleRef::get(v).unitnumber());
            }
            return max_unitnumber.into();
        }

        // Sort by the primary vehicle; we just want all vehicles that share the same orders to form
        // a contiguous range.
        let first_shared_of =
            |v: VehicleID| first_shared(VehicleRef::get(v)).map_or(0, VehicleRef::shell_address);
        vehicles.sort_by_key(|&v| first_shared_of(v));

        let mut max_num_vehicles = 0;

        let mut begin = 0;
        while begin != vehicles.len() {
            let first_shared = first_shared_of(vehicles[begin]);
            let end = vehicles[begin..]
                .iter()
                .position(|&v| first_shared_of(v) != first_shared)
                .map_or(vehicles.len(), |count| begin + count);

            vehgroups.push(GUIVehicleGroup {
                vehicles_begin: begin,
                vehicles_end: end,
            });

            max_num_vehicles = max_num_vehicles.max(end - begin);

            begin = end;
        }
        max_num_vehicles
    }

    /// `CargoFilter` for each group: check whether a vehicle can carry a specific cargo.
    fn filter(&mut self, cargo_type: CargoType) {
        let vehicles = &self.vehicles;
        // Check if any vehicle in the group matches; if so, the whole group does.
        self.vehgroups.filter(|group| {
            let mut vehicles = group.of(vehicles).iter();
            vehicles.any(|&v| cargo_filter_single(VehicleRef::get(v), cargo_type))
        });
    }

    /// `vehgroups.Sort()`, by the order of the list.
    fn sort(&mut self, grouping: GroupBy) -> bool {
        let vehicles = &self.vehicles;
        let sort_type = usize::from(self.vehgroups.sort_type());
        match grouping {
            GroupBy::GB_NONE => {
                let sorter = VEHICLE_GROUP_NONE_SORTER_FUNCS[sort_type];
                let first =
                    |group: &GUIVehicleGroup| VehicleRef::get(vehicles[group.vehicles_begin]);
                self.vehgroups.sort(|a, b| sorter(first(a), first(b)))
            }
            GroupBy::GB_SHARED_ORDERS => {
                let sorter = VEHICLE_GROUP_SHARED_ORDERS_SORTER_FUNCS[sort_type];
                self.vehgroups.sort(|&a, &b| sorter(vehicles, a, b))
            }
            _ => not_reached(),
        }
    }
}

/// `BaseVehicleListWindow`: what a window with a list of vehicles holds.
pub(crate) struct BaseVehicleListWindow {
    /// How we want to group the list.
    grouping: Cell<GroupBy>,
    vehicles: WindowCell<Vehicles>,
    /// The number of digits of the highest unit number.
    unitnumber_digits: Cell<u32>,
    /// Identifier of the vehicle list we want to currently show.
    vli: Cell<VehicleListIdentifier>,
    /// Selected cargo filter index
    cargo_filter_criteria: Cell<CargoType>,
    /// Width of the arrow in the small order list.
    order_arrow_width: Cell<i32>,
    used_cargoes: Cell<CargoTypes>,
    /// Selected vehicle
    vehicle_sel: Cell<VehicleID>,
    /// Whether the list was drawn with the icons of cargoes.
    last_overlay_state: Cell<bool>,
}

impl BaseVehicleListWindow {
    /// The constructor.
    #[expect(unsafe_code, reason = "loads the module's static")]
    pub(crate) fn new(vli: VehicleListIdentifier) -> Self {
        // SAFETY: The module's contract.
        let grouping = unsafe { grouping_entry(vli.r#type, vli.vtype).read() };
        let base = Self {
            grouping: Cell::new(grouping),
            vehicles: WindowCell::new(Vehicles {
                vehicles: Vec::new(),
                vehgroups: GUIList::new(),
            }),
            unitnumber_digits: Cell::new(0),
            vli: Cell::new(vli),
            cargo_filter_criteria: Cell::new(CargoType::from_base(0)),
            order_arrow_width: Cell::new(0),
            used_cargoes: Cell::new(CargoTypes::from_base(0)),
            vehicle_sel: Cell::new(VehicleID::Invalid),
            last_overlay_state: Cell::new(false),
        };
        base.update_sorting_from_grouping();
        base
    }

    /// `grouping`.
    pub(crate) fn grouping(&self) -> GroupBy {
        self.grouping.get()
    }

    /// `vli`.
    pub(crate) fn vli(&self) -> VehicleListIdentifier {
        self.vli.get()
    }

    /// `vli.SetIndex(index)`.
    pub(crate) fn set_index(&self, index: u32) {
        self.vli.set(VehicleListIdentifier {
            index,
            ..self.vli.get()
        });
    }

    /// `vehicle_sel`.
    pub(crate) fn vehicle_sel(&self) -> VehicleID {
        self.vehicle_sel.get()
    }

    /// `vehicle_sel = v`.
    pub(crate) fn set_vehicle_sel(&self, v: VehicleID) {
        self.vehicle_sel.set(v);
    }

    /// `vehicles.size()`.
    pub(crate) fn len(&self) -> usize {
        self.vehicles.with(|list| list.vehicles.len())
    }

    /// `vehicles.empty()`.
    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `vehicles[0]`, unless it has been deleted since the list was built.
    pub(crate) fn first_vehicle(&self) -> Option<VehicleRef> {
        let first = self.vehicles.with(|list| list.vehicles[0]);
        VehicleRef::get_if_valid(first)
    }

    /// Lend `vehicles` to a closure that enters no window.
    pub(crate) fn with_vehicles<R>(&self, read: impl FnOnce(&[VehicleID]) -> R) -> R {
        self.vehicles.with(|list| read(&list.vehicles))
    }

    /// `GetSingleVehicle` of the group at a place of the list.
    pub(crate) fn single_vehicle(&self, place: usize) -> VehicleRef {
        self.vehicles
            .with(|list| list.vehgroups[place].get_single_vehicle(&list.vehicles))
    }

    /// Use `vehgroups`. `access` enters no window.
    pub(crate) fn with_groups<R>(
        &self,
        access: impl FnOnce(&mut GUIList<GUIVehicleGroup>) -> R,
    ) -> R {
        self.vehicles.with_mut(|list| access(&mut list.vehgroups))
    }

    /// `vehgroups.SetSortType(n_type)`.
    fn set_sort_type(&self, n_type: u8) {
        let sorters = sorters(self.grouping.get());
        self.with_groups(|groups| groups.set_sort_type(n_type, sorters));
    }

    /// `*this->sorting = this->vehgroups.GetListing()`: keep the order of the list for the next one
    /// of its vehicle type and grouping.
    #[expect(unsafe_code, reason = "stores to the module's static")]
    pub(crate) fn save_sorting(&self) {
        let listing = self.vehicles.with(|list| list.vehgroups.get_listing());
        // SAFETY: The module's contract.
        unsafe { sorting_entry(self.grouping.get(), self.vli.get().vtype).write(listing) };
    }

    /// `UpdateSortingFromGrouping`.
    #[expect(unsafe_code, reason = "loads the module's static")]
    fn update_sorting_from_grouping(&self) {
        // SAFETY: The module's contract.
        let listing = unsafe { sorting_entry(self.grouping.get(), self.vli.get().vtype).read() };
        self.vehicles.with_mut(|list| {
            list.vehgroups.set_listing(listing);
            list.vehgroups.force_rebuild();
            list.vehgroups.need_resort();
        });
    }

    /// `UpdateVehicleGroupBy`.
    #[expect(unsafe_code, reason = "stores to the module's static")]
    fn update_vehicle_group_by(&self, group_by: GroupBy) {
        if self.grouping.get() != group_by {
            // Save the old sorting option, so that if we change the grouping option back later on,
            // UpdateSortingFromGrouping() will automatically restore the saved sorting option.
            self.save_sorting();

            self.grouping.set(group_by);
            let vli = self.vli.get();
            // SAFETY: The module's contract.
            unsafe { grouping_entry(vli.r#type, vli.vtype).write(group_by) };
            self.update_sorting_from_grouping();
        }
    }

    /// `GetVehicleSorterNames`.
    fn get_vehicle_sorter_names(&self) -> &'static [StringID] {
        match (self.grouping.get(), using_wallclock_units(false)) {
            (GroupBy::GB_NONE, true) => &VEHICLE_GROUP_NONE_SORTER_NAMES_WALLCLOCK,
            (GroupBy::GB_NONE, false) => &VEHICLE_GROUP_NONE_SORTER_NAMES_CALENDAR,
            (GroupBy::GB_SHARED_ORDERS, true) => {
                &VEHICLE_GROUP_SHARED_ORDERS_SORTER_NAMES_WALLCLOCK
            }
            (GroupBy::GB_SHARED_ORDERS, false) => {
                &VEHICLE_GROUP_SHARED_ORDERS_SORTER_NAMES_CALENDAR
            }
            _ => not_reached(),
        }
    }

    /// `BuildVehicleList`: the list of the window `w`, whose scrollbar is `vscroll`.
    pub(crate) fn build_vehicle_list(&self, w: WindowRef, vscroll: WidgetID) {
        let groups = self.vehicles.with_mut(|list| {
            if !list.vehgroups.need_rebuild() {
                return None;
            }

            let vli = self.vli.get();
            debug!(
                misc,
                3,
                "Building vehicle list type {} for company {} given index {}",
                vli.r#type.to_underlying(),
                vli.company.base(),
                vli.index
            );

            generate_vehicle_sort_list(&mut list.vehicles, vli);

            let mut used = CargoTypes::from_base(0);
            for &v in &list.vehicles {
                set_cargoes(&mut used, VehicleRef::get(v));
            }
            self.used_cargoes.set(used);

            let number = list.build_groups(self.grouping.get());
            self.unitnumber_digits
                .set(count_digits_for_allocating_space(number));
            self.filter_vehicle_list(list);

            list.vehgroups.rebuild_done();
            Some(list.vehgroups.len())
        });
        if let Some(count) = groups {
            w.scrollbar(vscroll).set_count(count);
        }
    }

    /// `SortVehicleList`.
    pub(crate) fn sort_vehicle_list(&self) {
        let grouping = self.grouping.get();
        if self.vehicles.with_mut(|list| list.sort(grouping)) {
            return;
        }

        // invalidate cached values for name sorter - vehicle names could change
        invalidate_name_cache();
    }

    /// `SetCargoFilter`: set cargo filter for the vehicle group list.
    fn set_cargo_filter(&self, cargo_type: CargoType) {
        if self.cargo_filter_criteria.get() != cargo_type {
            self.cargo_filter_criteria.set(cargo_type);
            self.vehicles
                .with_mut(|list| list.vehgroups.force_rebuild());
        }
    }

    /// `SetCargoFilterArray`: set the cargo filter criteria. The list stays as it is until the next
    /// rebuild.
    fn set_cargo_filter_array(&self) {
        self.cargo_filter_criteria.set(CargoFilterCriteria::CF_ANY);
    }

    /// `FilterVehicleList`: filter the engine list against the currently selected cargo filter.
    ///
    /// The filter is off if the criteria is 'Show All'.
    fn filter_vehicle_list(&self, list: &mut Vehicles) {
        let cargo_type = self.cargo_filter_criteria.get();
        if cargo_type != CargoFilterCriteria::CF_ANY {
            list.filter(cargo_type);
        }

        let selected = self.vehicle_sel.get();
        if list.vehicles.is_empty() {
            // No vehicle passed through the filter, invalidate the previously selected vehicle
            self.vehicle_sel.set(VehicleID::Invalid);
        } else if selected != VehicleID::Invalid
            && !list.vehicles.contains(&VehicleRef::get(selected).index())
        {
            // previously selected engine didn't pass the filter, remove selection
            self.vehicle_sel.set(VehicleID::Invalid);
        }
    }

    /// `GetActionDropdownSize`: compute the size for the Action dropdown. `show` is what the menu
    /// includes.
    fn get_action_dropdown_size(&self, show: ShownActions) -> Dimension {
        let size = |text| get_string_id_bounding_box(text, FontSize::FS_NORMAL);
        let mut d = Dimension::default();

        if show.autoreplace {
            d = maxdim(d, size(STR_VEHICLE_LIST_REPLACE_VEHICLES));
        }
        d = maxdim(d, size(STR_VEHICLE_LIST_SEND_FOR_SERVICING));
        d = maxdim(d, size(self.vehicle_depot_name()));

        if show.group {
            d = maxdim(d, size(STR_GROUP_ADD_SHARED_VEHICLE));
            d = maxdim(d, size(STR_GROUP_REMOVE_ALL_VEHICLES));
        } else if show.create {
            d = maxdim(d, size(STR_VEHICLE_LIST_CREATE_GROUP));
        }

        d
    }

    /// `vehicle_depot_name[vli.vtype]`.
    fn vehicle_depot_name(&self) -> StringID {
        VEHICLE_DEPOT_NAME[usize::from(self.vli.get().vtype.to_underlying())]
    }

    /// `OnInit`.
    pub(crate) fn on_init(&self) {
        let width = |text| {
            let text = get_string(text, []);
            get_string_bounding_box(&text, FontSize::FS_SMALL).width
        };
        let arrow = width(STR_JUST_LEFT_ARROW).max(width(STR_JUST_RIGHT_ARROW));
        self.order_arrow_width.set(arrow.cast_signed());
        self.set_cargo_filter_array();
    }

    /// `cargo_filter_criteria`.
    pub(crate) fn cargo_filter_criteria(&self) -> CargoType {
        self.cargo_filter_criteria.get()
    }

    /// `BuildCargoDropDownList`: build drop down list for cargo filter selection. If `full`, build
    /// list with all cargo types, instead of only used cargo types.
    fn build_cargo_drop_down_list(&self, full: bool) -> DropDownList {
        let mut list = DropDownList::new();

        for criteria in [
            // Add item for disabling filtering.
            CargoFilterCriteria::CF_ANY,
            // Add item for freight (i.e. vehicles with cargo capacity and with no passenger capacity).
            CargoFilterCriteria::CF_FREIGHT,
            // Add item for vehicles not carrying anything, e.g. train engines.
            CargoFilterCriteria::CF_NONE,
        ] {
            let label = get_string(get_cargo_filter_label(criteria), []);
            let value = criteria.base().into();
            list.push(make_drop_down_list_string_item(label, value, false, false));
        }

        // Add cargos
        let d = get_largest_cargo_icon_size();
        for cs in iterate_sorted_cargo_specs() {
            let used = self.used_cargoes.get().has_bit(cs.index());
            if !full && !used {
                continue;
            }
            list.push(make_drop_down_list_icon_item(
                Some(d),
                (cs.get_cargo_icon(), PAL_NONE),
                get_string(cs.name(), []),
                cs.index().base().into(),
                false,
                !used,
            ));
        }

        list
    }

    /// `BuildActionDropdownList`: the items of the Action dropdown window. `show` is what it
    /// includes.
    pub(crate) fn build_action_dropdown_list(&self, show: ShownActions) -> DropDownList {
        let mut list = DropDownList::new();
        let item = |text, value: ActionDropdownItem| {
            make_drop_down_list_string_item(get_string(text, []), value.0.into(), false, false)
        };

        // Autoreplace actions.
        if show.autoreplace {
            let replace = ActionDropdownItem::ADI_REPLACE;
            list.push(item(STR_VEHICLE_LIST_REPLACE_VEHICLES, replace));
            list.push(make_drop_down_list_divider_item());
        }

        // Group actions.
        if show.group {
            let add_shared = ActionDropdownItem::ADI_ADD_SHARED;
            list.push(item(STR_GROUP_ADD_SHARED_VEHICLE, add_shared));
            let remove_all = ActionDropdownItem::ADI_REMOVE_ALL;
            list.push(item(STR_GROUP_REMOVE_ALL_VEHICLES, remove_all));
            list.push(make_drop_down_list_divider_item());
        } else if show.create {
            let create_group = ActionDropdownItem::ADI_CREATE_GROUP;
            list.push(item(STR_VEHICLE_LIST_CREATE_GROUP, create_group));
            list.push(make_drop_down_list_divider_item());
        }

        // Depot actions.
        let service = ActionDropdownItem::ADI_SERVICE;
        list.push(item(STR_VEHICLE_LIST_SEND_FOR_SERVICING, service));
        list.push(item(
            self.vehicle_depot_name(),
            ActionDropdownItem::ADI_DEPOT,
        ));

        list
    }

    /// `GetSingleVehicle` of the group at a place of the list, unless the vehicle has been deleted
    /// since the list was built.
    pub(crate) fn live_single_vehicle(&self, place: usize) -> Option<VehicleRef> {
        self.vehicles.with(|list| {
            let v = list.vehgroups[place].single_vehicle_id(&list.vehicles);
            VehicleRef::get_if_valid(v)
        })
    }

    /// `vehicles_begin[0]` of the group at a place of the list, or the next that has not been deleted
    /// since the list was built.
    pub(crate) fn first_live_vehicle(&self, place: usize) -> Option<VehicleRef> {
        self.vehicles.with(|list| {
            let vehgroup = list.vehgroups[place];
            native_assert!(vehgroup.num_vehicles() > 0);
            let mut vehicles = vehgroup.of(&list.vehicles).iter();
            vehicles.find_map(|&v| VehicleRef::get_if_valid(v))
        })
    }

    /// The vehicles of the group at a place of the list, without those deleted since it was built,
    /// and the first of them. None if all are deleted.
    pub(crate) fn live_vehicles_of_group(
        &self,
        place: usize,
    ) -> Option<(VehicleRef, Vec<VehicleID>)> {
        self.vehicles.with(|list| {
            let vehicles = list.vehgroups[place].of(&list.vehicles).iter();
            let mut live = vehicles.filter_map(|&v| VehicleRef::get_if_valid(v));
            let first = live.next()?;
            let vehicles = std::iter::once(first).chain(live);
            Some((first, vehicles.map(VehicleRef::index).collect()))
        })
    }

    /// `DrawVehicleListItems`: draw all the vehicle list items that the scrollbar `vscroll` of the
    /// window `w` shows. `selected_vehicle` is the vehicle that is to be highlighted, `line_height`
    /// the height of a single item line, and `r` the rectangle with edge positions of the matrix
    /// widget.
    pub(crate) fn draw_vehicle_list_items(
        &self,
        w: WindowRef,
        vscroll: WidgetID,
        selected_vehicle: VehicleID,
        line_height: i32,
        r: Rect,
    ) {
        let line = r.with_height(line_height, false);
        let ir = line.shrink_across(widget_dimensions().matrix, RectPadding::ZERO);
        let columns = Columns::new(ir, self.unitnumber_digits.get(), self.vli.get().vtype);

        self.vehicles.with(|list| {
            let visible = w.scrollbar(vscroll).visible_range(list.vehgroups.len());
            let mut dy = 0;
            for &vehgroup in &list.vehgroups[visible] {
                let row = Row {
                    ir: ir.translate(0, dy),
                    columns: &columns,
                    selected_vehicle,
                    order_arrow_width: self.order_arrow_width.get(),
                };
                match self.grouping.get() {
                    GroupBy::GB_NONE => {
                        let v = vehgroup.get_single_vehicle(&list.vehicles);
                        row.draw_profit(&GroupProfit::of(std::iter::once(v)), vehgroup.factor());
                        row.draw_vehicle(v);
                    }
                    GroupBy::GB_SHARED_ORDERS => {
                        let vehicles = vehgroup.of(&list.vehicles);
                        let profit = GroupProfit::of(vehicles.iter().map(|&v| VehicleRef::get(v)));
                        row.draw_profit(&profit, vehgroup.factor());
                        row.draw_shared(vehicles);
                    }
                    _ => not_reached(),
                }

                dy += line_height;
            }
        });
    }
}

/// What the windows with such a list do alike, in the callbacks of the original's names.
impl BaseVehicleListWindow {
    /// `UpdateWidgetSize` of the button that turns the order round.
    pub(crate) fn sort_button_size(w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let text = w.core_widget(widget).string();
        let mut d = get_string_id_bounding_box(text, FontSize::FS_NORMAL);
        // Doubled since the string is centred and it also looks better.
        d.width += size.padding.width + sort_button_width() * 2;
        d.height += size.padding.height;
        size.size = maxdim(size.size, d);
    }

    /// `UpdateWidgetSize` of the menu of groupings.
    pub(crate) fn grouping_menu_size(size: &mut WidgetSize) {
        let width = get_string_list_width(&VEHICLE_GROUP_BY_NAMES, FontSize::FS_NORMAL);
        size.size.width = width + size.padding.width;
    }

    /// `UpdateWidgetSize` of the menu of orders.
    pub(crate) fn sorting_menu_size(size: &mut WidgetSize) {
        let width = |texts: &[StringID]| get_string_list_width(texts, FontSize::FS_NORMAL);
        size.size.width = width(&VEHICLE_GROUP_NONE_SORTER_NAMES_CALENDAR)
            .max(width(&VEHICLE_GROUP_NONE_SORTER_NAMES_WALLCLOCK))
            .max(width(&VEHICLE_GROUP_SHARED_ORDERS_SORTER_NAMES_CALENDAR))
            .max(width(&VEHICLE_GROUP_SHARED_ORDERS_SORTER_NAMES_WALLCLOCK))
            + size.padding.width;
    }

    /// `UpdateWidgetSize` of the menu of cargoes.
    pub(crate) fn cargo_menu_size(&self, size: &mut WidgetSize) {
        let list = self.build_cargo_drop_down_list(true);
        let width = list.get_dimension().width + size.padding.width;
        size.size.width = size.size.width.max(width);
    }

    /// `UpdateWidgetSize` of the menu of actions, which can include what `show` says.
    pub(crate) fn action_menu_size(&self, show: ShownActions, size: &mut WidgetSize) {
        let mut d = self.get_action_dropdown_size(show);
        d.height += size.padding.height;
        d.width += size.padding.width;
        size.size = maxdim(size.size, d);
    }

    /// The name of the order of the list, for its menu.
    pub(crate) fn sorter_name(&self) -> StringID {
        let sort_type = self.with_groups(|groups| groups.sort_type());
        self.get_vehicle_sorter_names()[usize::from(sort_type)]
    }

    /// `DrawWidget` of the button that turns the order round: draw arrow pointing up/down for
    /// ascending/descending sorting
    pub(crate) fn draw_sort_order(&self, w: WindowRef, widget: WidgetID) {
        let state = if self.with_groups(|groups| groups.is_desc_sort_order()) {
            SortButtonState::SBS_DOWN
        } else {
            SortButtonState::SBS_UP
        };
        w.draw_sort_button_state(widget, state);
    }

    /// `OnMouseLoop`: draw the list again when the icons of cargoes come or go.
    pub(crate) fn on_mouse_loop(&self, w: WindowRef) {
        if self.last_overlay_state.get() != show_cargo_icon_overlay() {
            self.last_overlay_state.set(show_cargo_icon_overlay());
            w.set_dirty();
        }
    }

    /// `OnClick`: flip sorting method ascending/descending
    pub(crate) fn flip_sort_order(&self, w: WindowRef) {
        self.with_groups(GUIList::toggle_sort_order);
        w.set_dirty();
    }

    /// `OnClick`: select grouping option dropdown menu
    pub(crate) fn show_grouping_menu(&self, w: WindowRef, widget: WidgetID) {
        let selected = self.grouping.get().to_underlying().into();
        show_drop_down_menu(w, &VEHICLE_GROUP_BY_NAMES, selected, widget, 0, 0, 0);
    }

    /// `OnClick`: select sorting criteria dropdown menu
    pub(crate) fn show_sorting_menu(&self, w: WindowRef, widget: WidgetID) {
        let selected = self.with_groups(|groups| groups.sort_type());
        let vtype = self.vli.get().vtype;
        let ground = vtype == VehicleType::VEH_TRAIN || vtype == VehicleType::VEH_ROAD;
        let hidden_mask = if ground { 0 } else { 1 << 10 };
        let names = self.get_vehicle_sorter_names();
        show_drop_down_menu(w, names, selected.into(), widget, 0, hidden_mask, 0);
    }

    /// `OnClick`: select filtering criteria dropdown menu
    pub(crate) fn show_cargo_menu(&self, w: WindowRef, widget: WidgetID) {
        let list = self.build_cargo_drop_down_list(false);
        let selected = self.cargo_filter_criteria.get().base().into();
        show_drop_down_list(w, list, selected, widget, 0, DropDownOptions::EMPTY);
    }

    /// `OnClick`: start or stop all vehicles of the list
    pub(crate) fn start_stop_all(&self, do_start: bool) {
        CmdMassStartStopVehicle {
            tile: TileIndex::from_base(0),
            do_start,
            vehicle_list_window: true,
            vli: self.vli.get(),
        }
        .post(StringID::from_base(0), CommandCallback::NONE);
    }

    /// `OnDropdownSelect` of the menu of groupings.
    pub(crate) fn select_grouping(&self, index: i32) {
        self.update_vehicle_group_by(GroupBy::from_index(index));
    }

    /// `OnDropdownSelect` of the menu of orders.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`SetSortType` takes the index of the item as a byte"
    )]
    pub(crate) fn select_sorting(&self, index: i32) {
        self.set_sort_type(index as u8);
    }

    /// `OnDropdownSelect` of the menu of cargoes: select a cargo filter criteria
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`SetCargoFilter` takes the index of the item as a byte"
    )]
    pub(crate) fn select_cargo(&self, index: i32) {
        self.set_cargo_filter(CargoType::from_base(index as u8));
    }

    /// `ADI_SERVICE` and `ADI_DEPOT`: send all vehicles for servicing or to depots.
    pub(crate) fn send_to_depots(&self, item: ActionDropdownItem) {
        let service = if item == ActionDropdownItem::ADI_SERVICE {
            DepotCommandFlags::from_element(DepotCommandFlag::Service)
        } else {
            DepotCommandFlags::EMPTY
        };
        let mass_send = DepotCommandFlags::from_element(DepotCommandFlag::MassSend);
        let vli = self.vli.get();
        CmdSendVehicleToDepot {
            veh_id: VehicleID::Invalid,
            depot_cmd: service.with(mass_send),
            vli,
        }
        .post(get_cmd_send_to_depot_msg(vli.vtype), CommandCallback::NONE);
    }

    /// `ADI_CREATE_GROUP`: make a group of all vehicles.
    pub(crate) fn create_group(&self) {
        CmdAddVehicleGroup {
            group_id: GroupID::NEW_GROUP,
            veh_id: VehicleID::Invalid,
            add_shared: false,
            vli: self.vli.get(),
        }
        .post(
            StringID::from_base(0),
            CommandCallback::CcAddVehicleNewGroup,
        );
    }
}

/// One of the four strings for the vehicle types, of which `trains` is the first.
pub(crate) fn for_type(trains: StringID, vtype: VehicleType) -> StringID {
    StringID::from_base(trains.base() + u32::from(vtype.to_underlying()))
}

/// `SetBit(cargoes, ..)` for each part of a vehicle that can carry cargo.
fn set_cargoes(cargoes: &mut CargoTypes, v: VehicleRef) {
    for u in parts_of_consist(v) {
        if u.cargo_cap() > 0 {
            cargoes.set_bit(u.cargo_type());
        }
    }
}

/// `GetCargoFilterLabel`.
pub(crate) fn get_cargo_filter_label(cargo_type: CargoType) -> StringID {
    match cargo_type {
        CargoFilterCriteria::CF_ANY => STR_CARGO_TYPE_FILTER_ALL,
        CargoFilterCriteria::CF_FREIGHT => STR_CARGO_TYPE_FILTER_FREIGHT,
        CargoFilterCriteria::CF_NONE => STR_CARGO_TYPE_FILTER_NONE,
        _ => cargo_spec_get(cargo_type).name(),
    }
}

/// What the menu of actions includes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShownActions {
    /// If true include the autoreplace item.
    pub(crate) autoreplace: bool,
    /// If true include group-related stuff.
    pub(crate) group: bool,
    /// If true include group-create item.
    pub(crate) create: bool,
}

// Drawing

/// A text in the small font.
fn small(colour: TextColour) -> TextStyle {
    TextStyle {
        colour,
        fontsize: FontSize::FS_SMALL,
        ..TextStyle::DEFAULT
    }
}

/// The name of a station in a small order list.
fn draw_station_name(station: StationID, left: i32, right: i32, y: i32) {
    let name = get_string(STR_STATION_NAME, [integer(station.base())]);
    draw_string(left, right, y, &name, small(TextColour::TC_BLACK));
}

/// The left and the right edge of the names of stations beside the arrow.
fn beside_arrow(left: i32, right: i32, order_arrow_width: i32) -> (i32, i32) {
    if current_text_dir() == TextDirection::TD_RTL {
        (left, right - order_arrow_width)
    } else {
        (left + order_arrow_width, right)
    }
}

/// `DrawSmallOrderList` of a vehicle, from its order `start` on.
fn draw_small_order_list(
    v: VehicleRef,
    (left, right): (i32, i32),
    mut y: i32,
    order_arrow_width: i32,
    start: VehicleOrderID,
) {
    let Some(orders) = order_list(v).filter(|orders| !orders.is_empty()) else {
        return;
    };

    let rtl = current_text_dir() == TextDirection::TD_RTL;
    let (name_left, name_right) = beside_arrow(left, right, order_arrow_width);
    let mut i = 0;
    let mut oid = start;

    loop {
        if oid == v.cur_real_order_index() {
            let arrow = if rtl {
                STR_JUST_LEFT_ARROW
            } else {
                STR_JUST_RIGHT_ARROW
            };
            let arrow = get_string(arrow, []);
            draw_string(left, right, y, &arrow, small(TextColour::TC_BLACK));
        }

        let order = orders.order(oid.base().into()).view();
        if order.is_type(OrderType::OT_GOTO_STATION) {
            draw_station_name(
                order.get_destination().to_station_id(),
                name_left,
                name_right,
                y,
            );

            y += get_height(FontSize::FS_SMALL);
            i += 1;
            if i == 4 {
                break;
            }
        }

        oid = orders.get_next(oid);
        if oid == start {
            break;
        }
    }
}

/// `DrawSmallOrderList` of an order list: draw small order list in the vehicle GUI, but without the
/// little black arrow. This is used for shared order groups.
fn draw_small_shared_order_list(
    orderlist: Option<OrderListRef>,
    (left, right): (i32, i32),
    mut y: i32,
    order_arrow_width: i32,
) {
    let Some(orderlist) = orderlist else {
        return;
    };

    let (left, right) = beside_arrow(left, right, order_arrow_width);
    let mut i = 0;

    for place in 0..orderlist.len() {
        let order = orderlist.order(place).view();
        if order.is_type(OrderType::OT_GOTO_STATION) {
            draw_station_name(order.get_destination().to_station_id(), left, right, y);

            y += get_height(FontSize::FS_SMALL);
            i += 1;
            if i == 4 {
                break;
            }
        }
    }
}

/// `GetVehicleListHeight`: get the height of a vehicle in the vehicle list GUIs. `type` is the
/// vehicle type to look at, and the resulting height must be dividable by `divisor`.
pub(crate) fn get_vehicle_list_height(r#type: VehicleType, divisor: u32) -> u32 {
    let small = get_height(FontSize::FS_SMALL).cast_unsigned();
    let matrix = widget_dimensions().matrix.vertical();
    // Name + vehicle + profit
    let mut base = scale_gui_trad(get_vehicle_height(r#type)).cast_unsigned() + 2 * small + matrix;
    // Drawing of the 4 small orders + profit
    if r#type >= VehicleType::VEH_SHIP {
        base = base.max(6 * small + matrix);
    }

    if divisor == 1 {
        return base;
    }

    // Make sure the height is dividable by divisor
    let rem = base % divisor;
    base + if rem == 0 { 0 } else { divisor - rem }
}

/// `GetUnitNumberWidth`: get width required for the formatted unit number display, in pixels.
/// `digits` is the number of digits required for unit number.
fn get_unit_number_width(digits: u32) -> u32 {
    let number = integer(get_param_max_digits(digits, FontSize::FS_NORMAL));
    let text = get_string(STR_JUST_COMMA, [number]);
    get_string_bounding_box(&text, FontSize::FS_NORMAL).width
}

/// `DrawVehicleProfitButton`: draw the vehicle profit button in the vehicle list window.
fn draw_vehicle_profit_button(
    age: EconomyDate,
    display_profit_last_year: i64,
    num_vehicles: i64,
    (x, y): (i32, i32),
) {
    // draw profit-based coloured icons
    let spr = if age <= VEHICLE_PROFIT_MIN_AGE {
        SPR_PROFIT_NA
    } else if display_profit_last_year < 0 {
        SPR_PROFIT_NEGATIVE
    } else if display_profit_last_year < VEHICLE_PROFIT_THRESHOLD.saturating_mul(num_vehicles) {
        SPR_PROFIT_SOME
    } else {
        SPR_PROFIT_LOT
    };
    draw_icon(spr, x, y);
}

/// Draw a sprite in its own colours.
fn draw_icon(spr: SpriteID, x: i32, y: i32) {
    draw_sprite(spr, PAL_NONE, x, y, None, gui_zoom());
}

/// Where the parts of each line are across it.
struct Columns {
    /// The texts beside the number.
    text: Range<i32>,
    /// The small order list, which ships and aircraft have.
    orders: Option<(i32, i32)>,
    /// The pictures.
    image_left: i32,
    image_right: i32,
    /// The buttons below the number.
    button_x: i32,
    /// The height of the button of the profit.
    profit_height: i32,
}

impl Columns {
    /// The columns of the list in lines like `ir`.
    fn new(ir: Rect, unitnumber_digits: u32, vtype: VehicleType) -> Self {
        let rtl = current_text_dir() == TextDirection::TD_RTL;

        let (profit, _) = get_sprite_size(SPR_PROFIT_LOT, gui_zoom());
        let number_width = profit.width.max(get_unit_number_width(unitnumber_digits));
        let text_offset = number_width.cast_signed() + widget_dimensions().hsep_normal;
        let tr = ir.indent(text_offset, rtl);

        let show_orderlist = vtype >= VehicleType::VEH_SHIP;
        let order_offset = (scale_gui_trad(100) + text_offset).max(ir.width() / 2);
        let olr = ir.indent(order_offset, rtl);

        Self {
            text: tr.left..tr.right,
            orders: show_orderlist.then_some((olr.left, olr.right)),
            image_left: if rtl && show_orderlist {
                olr.right
            } else {
                tr.left
            },
            image_right: if !rtl && show_orderlist {
                olr.left
            } else {
                tr.right
            },
            button_x: if rtl {
                ir.right - profit.width.cast_signed()
            } else {
                ir.left
            },
            profit_height: profit.height.cast_signed(),
        }
    }
}

/// What a line says of the profit of its vehicles, read from each once.
struct GroupProfit {
    /// `GetDisplayProfitThisYear`.
    this_year: i64,
    /// `GetDisplayProfitLastYear`.
    last_year: i64,
    /// `GetOldestVehicleAge`.
    oldest_age: EconomyDate,
}

impl GroupProfit {
    /// The profit of the vehicles of a group, which has at least one.
    fn of(vehicles: impl Iterator<Item = VehicleRef>) -> Self {
        let each = vehicles.map(|v| Self {
            this_year: v.get_display_profit_this_year(),
            last_year: v.get_display_profit_last_year(),
            oldest_age: v.economy_age(),
        });
        each.reduce(|acc, v| Self {
            this_year: acc.this_year.saturating_add(v.this_year),
            last_year: acc.last_year.saturating_add(v.last_year),
            oldest_age: acc.oldest_age.max(v.oldest_age),
        })
        .expect("a group has a vehicle")
    }
}

/// One line of the list.
struct Row<'a> {
    ir: Rect,
    columns: &'a Columns,
    selected_vehicle: VehicleID,
    order_arrow_width: i32,
}

impl Row<'_> {
    /// Draw a small black text beside the number.
    fn draw_text(&self, y: i32, text: &[u8]) {
        let Range { start, end } = self.columns.text;
        draw_string(start, end, y, text, small(TextColour::TC_BLACK));
    }

    /// The height of the button of the profit.
    fn button_y(&self) -> i32 {
        self.ir.top + get_height(FontSize::FS_NORMAL) + widget_dimensions().vsep_normal
    }

    /// The profits of the group, and the button that goes by them.
    fn draw_profit(&self, profit: &GroupProfit, num_vehicles: i64) {
        let text = if using_wallclock_units(false) {
            STR_VEHICLE_LIST_PROFIT_THIS_PERIOD_LAST_PERIOD
        } else {
            STR_VEHICLE_LIST_PROFIT_THIS_YEAR_LAST_YEAR
        };
        let params = [signed(profit.this_year), signed(profit.last_year)];
        let Range { start, end } = self.columns.text;
        draw_string(
            start,
            end,
            self.ir.bottom
                - get_height(FontSize::FS_SMALL)
                - i32::from(widget_dimensions().framerect.bottom),
            &get_string(text, params),
            TextStyle::DEFAULT,
        );

        draw_vehicle_profit_button(
            profit.oldest_age,
            profit.last_year,
            num_vehicles,
            (self.columns.button_x, self.button_y()),
        );
    }

    /// The picture of a vehicle that begins `offset` pixels into the column.
    fn draw_image(&self, v: VehicleRef, offset: i32) {
        let picture = VehicleDraw {
            v,
            r: self
                .ir
                .with_x(self.columns.image_left + offset, self.columns.image_right),
            selection: self.selected_vehicle,
            image_type: EngineImageType::EIT_IN_LIST,
            skip: 0,
        };
        draw_vehicle_image(&picture, VehicleID::Invalid);
    }

    /// The number at the start of the line.
    fn draw_number(&self, number: u64, tc: TextColour) {
        let top = self.ir.top + i32::from(widget_dimensions().framerect.top);
        let number = get_string(STR_JUST_COMMA, [integer(number)]);
        let style = TextStyle {
            colour: tc,
            ..TextStyle::DEFAULT
        };
        draw_string(self.ir.left, self.ir.right, top, &number, style);
    }

    /// The name of the vehicle or of its group, and its cargoes if the player wants them.
    fn draw_name(&self, v: VehicleRef) {
        let name = if v.name().size != 0 {
            // The vehicle got a name so we will print it
            Some((STR_VEHICLE_NAME, integer(v.index().base())))
        } else if v.group_id() != GroupID::DEFAULT_GROUP {
            // The vehicle has no name, but is member of a group, so print group name
            Some((STR_GROUP_NAME, integer(v.group_id().base())))
        } else {
            None
        };

        let text = if settings_client().gui.show_cargo_in_vehicle_lists.get() {
            // Get the cargoes the vehicle can carry
            let mut vehicle_cargoes = CargoTypes::from_base(0);
            set_cargoes(&mut vehicle_cargoes, v);
            let vehicle_cargoes = integer(vehicle_cargoes.base());

            if let Some((text, id)) = name {
                // Print the name and the cargoes
                let cargo = integer(STR_VEHICLE_LIST_CARGO.base());
                let params = [integer(text.base()), id, cargo, vehicle_cargoes];
                get_string(STR_VEHICLE_LIST_NAME_AND_CARGO, params)
            } else {
                // The vehicle has no name, and is not a member of a group, so just print the
                // cargoes
                get_string(STR_VEHICLE_LIST_CARGO, [vehicle_cargoes])
            }
        } else if let Some((text, id)) = name {
            get_string(text, [id])
        } else {
            return;
        };
        self.draw_text(self.ir.top, &text);
    }

    /// `GB_NONE`: what the line of one vehicle shows besides the profit.
    fn draw_vehicle(&self, v: VehicleRef) {
        if v.vehicle_flags().test(VehicleFlag::PathfinderLost) {
            let y = self.button_y() + self.columns.profit_height;
            draw_icon(SPR_WARNING_SIGN, self.columns.button_x, y);
        }

        self.draw_image(v, 0);
        self.draw_name(v);

        if let Some(orders) = self.columns.orders {
            let y = self.ir.top + get_height(FontSize::FS_SMALL);
            let start = v.cur_real_order_index();
            draw_small_order_list(v, orders, y, self.order_arrow_width, start);
        }

        let tc = if v.is_chain_in_depot() {
            TextColour::TC_BLUE
        } else if v.age().base() > v.max_age().base() - CalendarTime::DAYS_IN_LEAP_YEAR {
            TextColour::TC_RED
        } else {
            TextColour::TC_BLACK
        };

        self.draw_number(v.unitnumber().into(), tc);
    }

    /// `GB_SHARED_ORDERS`: what the line of a group shows besides the profit.
    fn draw_shared(&self, vehicles: &[VehicleID]) {
        native_assert!(!vehicles.is_empty());

        let mut offset = 0;
        for &v in vehicles {
            if self.columns.image_left + offset >= self.columns.image_right {
                break; // Break if there is no more space to draw any more vehicles anyway.
            }
            self.draw_image(VehicleRef::get(v), offset);
            offset += widget_dimensions().hsep_wide;
        }

        if let Some(orders) = self.columns.orders {
            let y = self.ir.top + get_height(FontSize::FS_SMALL);
            let list = order_list(VehicleRef::get(vehicles[0]));
            draw_small_shared_order_list(list, orders, y, self.order_arrow_width);
        }

        self.draw_number(vehicles.len() as u64, TextColour::TC_BLACK);
    }
}
