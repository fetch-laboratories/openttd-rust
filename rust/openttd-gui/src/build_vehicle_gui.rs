/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What the window for building vehicles and that for replacing them share (`build_vehicle_gui.cpp`):
//! the orders of a list of engines, the tree of their variants, the drawing of the list, and the
//! details of an engine. Both windows are still C++ (#1512) and come here through the inline
//! functions of `engine_gui.h` and `vehicle_gui.h`.
//!
//! # Safety
//! The statics of this module are read and written on the thread that holds the game state alone,
//! by one load or store or by a borrow that ends before any other call. C++ reads and writes those
//! with a name of their own in place. An exported function borrows what its C++ caller passes
//! during the call alone, and no window changes its list while it sorts or draws it.

use crate::engine_gui::{
    get_total_capacity_of_articulated_parts, is_maglev, money, number, rail_type_names, velocity,
};
use crate::vehicle_gui::show_refit_options_list;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::cargo_type::{CargoArray, CargoLabel, CargoType, is_valid_cargo_type};
use openttd_kernels::cargotype::cargo_spec_get;
use openttd_kernels::economy_type::Price;
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::group_type::GroupID;
use openttd_kernels::gui_api::{
    AccelerationModel, ColourShade, CompanyRef, Dimension, EngineDisplayFlag, EngineDisplayFlags,
    EngineID, EngineImageType, EngineNameContext, EnginePicture, EngineRef, GUIBadgeClassesPtr,
    GUIEngineListItem, GameState, NativeEngineList, PAL_NONE, PALETTE_CRASH, RailVehicleTypes,
    Rect, RectPadding, RegisterSpan, SPR_CIRCLE_FOLDED, SPR_CIRCLE_UNFOLDED,
    SPR_GROUP_REPLACE_ACTIVE, ScrollbarRef, TestedEngineDetails, TextStyle, VehicleType, WidgetID,
    WindowRecord, WindowRef, apply_water_class_speed_frac, centre_bounds, clamp_to_i32,
    convert_date_to_ymd, date_to_year, draw_badge_column, draw_badge_name_list,
    draw_sprite_ignore_padding, draw_string, draw_string_multi_line, draw_vehicle_engine,
    engine_capabilities, engine_has_replacement_for_company, error_unknown_callback_result,
    get_aircraft_type_text, get_capacity_of_articulated_parts, get_cargo_type_by_label,
    get_colour_gradient, get_cost, get_display_default_capacity, get_display_max_speed,
    get_display_max_tractive_effort, get_display_weight, get_engine_palette, get_grf_config_name,
    get_grf_string_with_text_stack, get_grfid, get_group_num_engines, get_height,
    get_life_length_in_days, get_power, get_range, get_running_cost, get_scaled_sprite_size,
    get_sprite_size, get_string, get_string_bounding_box, get_vehicle_callback,
    get_vehicle_image_cell_size, gfx_draw_line, groups, gui_zoom,
    is_articulated_vehicle_refittable, iterate_sorted_cargo_specs, local_company,
    pack_engine_name_d_param, settings_client, settings_game, show_drop_down_menu, std_sort,
    str_natural_compare, to_percent16, using_wallclock_units, vehicle_resolver, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::newgrf::GrfSpecFeature;
use openttd_kernels::newgrf_callbacks::{CALLBACK_FAILED, CallbackID};
use openttd_kernels::newgrf_text_type::GRFStringID;
use openttd_kernels::services_assert::{native_assert, not_reached, shared};
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::{Integer, String};
use openttd_kernels::table::strings::{
    STR_EMPTY, STR_ENGINE_NAME, STR_HIDDEN_ENGINE_NAME, STR_JUST_COMMA,
    STR_PURCHASE_INFO_AIRCRAFT_CAPACITY, STR_PURCHASE_INFO_AIRCRAFT_RANGE,
    STR_PURCHASE_INFO_AIRCRAFT_TYPE, STR_PURCHASE_INFO_CAPACITY, STR_PURCHASE_INFO_COST,
    STR_PURCHASE_INFO_COST_REFIT, STR_PURCHASE_INFO_COST_REFIT_SPEED,
    STR_PURCHASE_INFO_COST_REFIT_WEIGHT, STR_PURCHASE_INFO_COST_SPEED,
    STR_PURCHASE_INFO_COST_WEIGHT, STR_PURCHASE_INFO_DESIGNED_LIFE, STR_PURCHASE_INFO_MAX_TE,
    STR_PURCHASE_INFO_PWAGPOWER_PWAGWEIGHT, STR_PURCHASE_INFO_RAILTYPES,
    STR_PURCHASE_INFO_REFITTABLE, STR_PURCHASE_INFO_RELIABILITY,
    STR_PURCHASE_INFO_RUNNINGCOST_PERIOD, STR_PURCHASE_INFO_RUNNINGCOST_YEAR,
    STR_PURCHASE_INFO_SPEED, STR_PURCHASE_INFO_SPEED_CANAL, STR_PURCHASE_INFO_SPEED_OCEAN,
    STR_PURCHASE_INFO_SPEED_POWER, STR_PURCHASE_INFO_WEIGHT_CWEIGHT, STR_SORT_BY_CARGO_CAPACITY,
    STR_SORT_BY_COST, STR_SORT_BY_ENGINE_ID, STR_SORT_BY_INTRO_DATE, STR_SORT_BY_MAX_SPEED,
    STR_SORT_BY_NAME, STR_SORT_BY_POWER, STR_SORT_BY_POWER_VS_RUNNING_COST, STR_SORT_BY_RANGE,
    STR_SORT_BY_RELIABILITY, STR_SORT_BY_RUNNING_COST, STR_SORT_BY_TRACTIVE_EFFORT,
};
use openttd_kernels::zoom_func::scale_sprite_trad;
use std::ptr::NonNull;

/// `GetEngineListHeight`: get the height of a single 'entry' in the engine lists, for the vehicle
/// type to get the height of.
fn get_engine_list_height(r#type: VehicleType) -> u32 {
    let text = get_height(FontSize::FS_NORMAL)
        .cast_unsigned()
        .wrapping_add(widget_dimensions().matrix.vertical());
    text.max(get_vehicle_image_cell_size(r#type, EngineImageType::EIT_PURCHASE).height)
}

/// `_engine_sort_last_criteria`: last set sort criteria, for each vehicle type.
#[unsafe(export_name = "_engine_sort_last_criteria")]
#[expect(unsafe_code, reason = "a static the C++ windows use by its symbol")]
static ENGINE_SORT_LAST_CRITERIA: GameState<[u8; 4]> = GameState::new([0; 4]);
/// `_engine_sort_last_order`: last set direction of the sort order, for each vehicle type.
#[unsafe(export_name = "_engine_sort_last_order")]
#[expect(unsafe_code, reason = "a static the C++ windows use by its symbol")]
static ENGINE_SORT_LAST_ORDER: GameState<[bool; 4]> = GameState::new([false; 4]);
/// `_engine_sort_show_hidden_engines`: last set 'show hidden engines' setting for each vehicle type.
#[unsafe(export_name = "_engine_sort_show_hidden_engines")]
#[expect(unsafe_code, reason = "a static the C++ windows use by its symbol")]
static ENGINE_SORT_SHOW_HIDDEN_ENGINES: GameState<[bool; 4]> = GameState::new([false; 4]);

/// `EngList_SortTypeFunction`: determines the order of two engines. The last argument is
/// `_engine_sort_direction`: `false` = descending, `true` = ascending.
///
/// For descending order: returns true if a < b. Vice versa for ascending order.
type EngListSortTypeFunction = fn(&GUIEngineListItem, &GUIEngineListItem, bool) -> bool;

/// Whether the first engine comes first, by how much its value is greater than the other's.
const fn in_order(r: i32, direction: bool) -> bool {
    if direction { r > 0 } else { r < 0 }
}

/// [`in_order`] for two engines, of which equal ones are sorted by their `EngineID`, since we want
/// consistent sorting.
fn in_order_or_by_number(
    r: i32,
    a: &GUIEngineListItem,
    b: &GUIEngineListItem,
    direction: bool,
) -> bool {
    // Use EngineID to sort instead since we want consistent sorting
    if r == 0 {
        return engine_number_sorter(a, b, direction);
    }
    in_order(r, direction)
}

/// The difference of two values that the original reads into an `int`.
const fn difference(va: u32, vb: u32) -> i32 {
    va.cast_signed().wrapping_sub(vb.cast_signed())
}

/// `EngineNumberSorter`: determines order of engines by engineID
fn engine_number_sorter(a: &GUIEngineListItem, b: &GUIEngineListItem, direction: bool) -> bool {
    let r = i32::from(EngineRef::get(a.engine_id).list_position())
        - i32::from(EngineRef::get(b.engine_id).list_position());

    in_order(r, direction)
}

/// `EngineIntroDateSorter`: determines order of engines by introduction date
fn engine_intro_date_sorter(a: &GUIEngineListItem, b: &GUIEngineListItem, direction: bool) -> bool {
    let va = EngineRef::get(a.engine_id).intro_date();
    let vb = EngineRef::get(b.engine_id).intro_date();
    let r = va.base().wrapping_sub(vb.base());

    in_order_or_by_number(r, a, b, direction)
}

/// `_last_engine`: cached values for [`engine_name_sorter`] to spare many `GetString()` calls
static LAST_ENGINE: GameState<[EngineID; 2]> = GameState::new([EngineID::Invalid; 2]);
/// `last_name` of `EngineNameSorter`: the names of those engines.
static LAST_NAME: GameState<[Vec<u8>; 2]> = GameState::new([const { Vec::new() }; 2]);

/// Set both elements of [`LAST_ENGINE`] to none.
#[expect(unsafe_code, reason = "one store to this module's variable")]
fn invalidate_name_cache() {
    // SAFETY: The module's contract.
    unsafe { LAST_ENGINE.get().write([EngineID::Invalid; 2]) };
}

/// Cache the name of the engine on one side of a comparison, unless the cache has it.
#[expect(unsafe_code, reason = "loads and stores of this module's variables")]
fn cache_name(side: usize, engine: EngineID) {
    // SAFETY: The module's contract: this copies the array.
    let mut last_engine = unsafe { LAST_ENGINE.get().read() };
    if engine == last_engine[side] {
        return;
    }
    last_engine[side] = engine;
    // SAFETY: As above.
    unsafe { LAST_ENGINE.get().write(last_engine) };
    let name = pack_engine_name_d_param(engine, EngineNameContext::PurchaseList, 0);
    let name = get_string(STR_ENGINE_NAME, [Integer(name)]);
    // SAFETY: As above; the borrow ends with the assignment.
    unsafe { (*LAST_NAME.get())[side] = name };
}

/// `EngineNameSorter`: determines order of engines by name
#[expect(unsafe_code, reason = "a borrow of this module's variable")]
fn engine_name_sorter(a: &GUIEngineListItem, b: &GUIEngineListItem, direction: bool) -> bool {
    cache_name(0, a.engine_id);
    cache_name(1, b.engine_id);

    // SAFETY: The module's contract: the comparison reads the names alone.
    let [name_a, name_b] = unsafe { &*LAST_NAME.get() };
    let r = str_natural_compare(name_a, name_b, false); // Sort by name (natural sorting).

    in_order_or_by_number(r, a, b, direction)
}

/// `EngineReliabilitySorter`: determines order of engines by reliability
fn engine_reliability_sorter(
    a: &GUIEngineListItem,
    b: &GUIEngineListItem,
    direction: bool,
) -> bool {
    let va = i32::from(EngineRef::get(a.engine_id).reliability());
    let vb = i32::from(EngineRef::get(b.engine_id).reliability());

    in_order_or_by_number(va - vb, a, b, direction)
}

/// `EngineCostSorter`: determines order of engines by purchase cost
fn engine_cost_sorter(a: &GUIEngineListItem, b: &GUIEngineListItem, direction: bool) -> bool {
    let va = get_cost(engine_capabilities(), EngineRef::get(a.engine_id));
    let vb = get_cost(engine_capabilities(), EngineRef::get(b.engine_id));
    let r = clamp_to_i32(va.saturating_sub(vb));

    in_order_or_by_number(r, a, b, direction)
}

/// `EngineSpeedSorter`: determines order of engines by speed
fn engine_speed_sorter(a: &GUIEngineListItem, b: &GUIEngineListItem, direction: bool) -> bool {
    let va = get_display_max_speed(engine_capabilities(), EngineRef::get(a.engine_id));
    let vb = get_display_max_speed(engine_capabilities(), EngineRef::get(b.engine_id));

    in_order_or_by_number(difference(va, vb), a, b, direction)
}

/// `EnginePowerSorter`: determines order of engines by power
fn engine_power_sorter(a: &GUIEngineListItem, b: &GUIEngineListItem, direction: bool) -> bool {
    let va = get_power(engine_capabilities(), EngineRef::get(a.engine_id));
    let vb = get_power(engine_capabilities(), EngineRef::get(b.engine_id));

    in_order_or_by_number(difference(va, vb), a, b, direction)
}

/// `EngineTractiveEffortSorter`: determines order of engines by tractive effort
fn engine_tractive_effort_sorter(
    a: &GUIEngineListItem,
    b: &GUIEngineListItem,
    direction: bool,
) -> bool {
    let va = get_display_max_tractive_effort(engine_capabilities(), EngineRef::get(a.engine_id));
    let vb = get_display_max_tractive_effort(engine_capabilities(), EngineRef::get(b.engine_id));

    in_order_or_by_number(difference(va, vb), a, b, direction)
}

/// `EngineRunningCostSorter`: determines order of engines by running costs
fn engine_running_cost_sorter(
    a: &GUIEngineListItem,
    b: &GUIEngineListItem,
    direction: bool,
) -> bool {
    let va = get_running_cost(engine_capabilities(), EngineRef::get(a.engine_id));
    let vb = get_running_cost(engine_capabilities(), EngineRef::get(b.engine_id));
    let r = clamp_to_i32(va.saturating_sub(vb));

    in_order_or_by_number(r, a, b, direction)
}

/// `EnginePowerVsRunningCostSorter`: determines order of engines by running costs
#[expect(
    clippy::cast_precision_loss,
    clippy::float_cmp,
    reason = "the original's conversion of Money to double, and its comparisons of the quotients"
)]
fn engine_power_vs_running_cost_sorter(
    a: &GUIEngineListItem,
    b: &GUIEngineListItem,
    direction: bool,
) -> bool {
    let s = engine_capabilities();
    let e_a = EngineRef::get(a.engine_id);
    let e_b = EngineRef::get(b.engine_id);
    let p_a = get_power(s, e_a);
    let p_b = get_power(s, e_b);
    let r_a = get_running_cost(s, e_a);
    let r_b = get_running_cost(s, e_b);
    // Check if running cost is zero in one or both engines.
    // If only one of them is zero then that one has higher value,
    // else if both have zero cost then compare powers.
    if r_a == 0 {
        if r_b == 0 {
            // If it is ambiguous which to return go with their ID
            if p_a == p_b {
                return engine_number_sorter(a, b, direction);
            }
            return direction != (p_a < p_b);
        }
        return !direction;
    }
    if r_b == 0 {
        return direction;
    }
    // Using double for more precision when comparing close values.
    // This shouldn't have any major effects in performance nor in keeping
    // the game in sync between players since it's used in GUI only in client side
    let v_a = f64::from(p_a) / r_a as f64;
    let v_b = f64::from(p_b) / r_b as f64;
    // Use EngineID to sort if both have same power/running cost,
    // since we want consistent sorting.
    // Also if both have no power then sort with reverse of running cost to simulate
    // previous sorting behaviour for wagons.
    if v_a == 0.0 && v_b == 0.0 {
        return engine_running_cost_sorter(b, a, direction);
    }
    if v_a == v_b {
        return engine_number_sorter(a, b, direction);
    }
    direction != (v_a < v_b)
}

/* Train sorting functions */

/// `RailVehInfo(engine)->railveh_type`.
fn railveh_type(engine: EngineID) -> RailVehicleTypes {
    EngineRef::get(engine).rail_veh_info().railveh_type()
}

/// `TrainEngineCapacitySorter`: determines order of train engines by capacity
fn train_engine_capacity_sorter(
    a: &GUIEngineListItem,
    b: &GUIEngineListItem,
    direction: bool,
) -> bool {
    let capacity = |engine| {
        let heads = if railveh_type(engine) == RailVehicleTypes::RAILVEH_MULTIHEAD {
            2
        } else {
            1
        };
        get_total_capacity_of_articulated_parts(engine).wrapping_mul(heads)
    };
    let va = capacity(a.engine_id);
    let vb = capacity(b.engine_id);

    in_order_or_by_number(difference(va, vb), a, b, direction)
}

/// `TrainEnginesThenWagonsSorter`: determines order of train engines by engine / wagon
fn train_engines_then_wagons_sorter(
    a: &GUIEngineListItem,
    b: &GUIEngineListItem,
    direction: bool,
) -> bool {
    let val_a = i32::from(railveh_type(a.engine_id) == RailVehicleTypes::RAILVEH_WAGON);
    let val_b = i32::from(railveh_type(b.engine_id) == RailVehicleTypes::RAILVEH_WAGON);

    in_order_or_by_number(val_a - val_b, a, b, direction)
}

/* Road vehicle sorting functions */

/// `RoadVehEngineCapacitySorter`: determines order of road vehicles by capacity
fn road_veh_engine_capacity_sorter(
    a: &GUIEngineListItem,
    b: &GUIEngineListItem,
    direction: bool,
) -> bool {
    let va = get_total_capacity_of_articulated_parts(a.engine_id);
    let vb = get_total_capacity_of_articulated_parts(b.engine_id);

    in_order_or_by_number(difference(va, vb), a, b, direction)
}

/* Ship vehicle sorting functions */

/// `ShipEngineCapacitySorter`: determines order of ships by capacity
fn ship_engine_capacity_sorter(
    a: &GUIEngineListItem,
    b: &GUIEngineListItem,
    direction: bool,
) -> bool {
    let s = engine_capabilities();
    let va = get_display_default_capacity(s, EngineRef::get(a.engine_id), None);
    let vb = get_display_default_capacity(s, EngineRef::get(b.engine_id), None);

    in_order_or_by_number(difference(va, vb), a, b, direction)
}

/* Aircraft sorting functions */

/// `Engine::GetDisplayDefaultCapacity(&mail_capacity)`: the capacity, and that for mail.
fn capacity_and_mail(e: EngineRef) -> (u32, u16) {
    let mut mail = 0_u16;
    let place = NonNull::from(&mut mail);
    let capacity = get_display_default_capacity(engine_capabilities(), e, Some(place));
    (capacity, mail)
}

/// `AircraftEngineCargoSorter`: determines order of aircraft by cargo
fn aircraft_engine_cargo_sorter(
    a: &GUIEngineListItem,
    b: &GUIEngineListItem,
    direction: bool,
) -> bool {
    let (va, mail_a) = capacity_and_mail(EngineRef::get(a.engine_id));
    let (vb, mail_b) = capacity_and_mail(EngineRef::get(b.engine_id));
    let mut r = difference(va, vb);

    if r == 0 {
        // The planes have the same passenger capacity. Check mail capacity instead
        r = i32::from(mail_a) - i32::from(mail_b);
    }
    in_order_or_by_number(r, a, b, direction)
}

/// `AircraftRangeSorter`: determines order of aircraft by range.
fn aircraft_range_sorter(a: &GUIEngineListItem, b: &GUIEngineListItem, direction: bool) -> bool {
    let r_a = i32::from(get_range(
        engine_capabilities(),
        EngineRef::get(a.engine_id),
    ));
    let r_b = i32::from(get_range(
        engine_capabilities(),
        EngineRef::get(b.engine_id),
    ));

    in_order_or_by_number(r_a - r_b, a, b, direction)
}

/// `_engine_sort_functions`: sort functions for the vehicle sort criteria, for each vehicle type.
static ENGINE_SORT_FUNCTIONS: [&[EngListSortTypeFunction]; 4] = [
    // Trains
    &[
        engine_number_sorter,
        engine_cost_sorter,
        engine_speed_sorter,
        engine_power_sorter,
        engine_tractive_effort_sorter,
        engine_intro_date_sorter,
        engine_name_sorter,
        engine_running_cost_sorter,
        engine_power_vs_running_cost_sorter,
        engine_reliability_sorter,
        train_engine_capacity_sorter,
    ],
    // Road vehicles
    &[
        engine_number_sorter,
        engine_cost_sorter,
        engine_speed_sorter,
        engine_power_sorter,
        engine_tractive_effort_sorter,
        engine_intro_date_sorter,
        engine_name_sorter,
        engine_running_cost_sorter,
        engine_power_vs_running_cost_sorter,
        engine_reliability_sorter,
        road_veh_engine_capacity_sorter,
    ],
    // Ships
    &[
        engine_number_sorter,
        engine_cost_sorter,
        engine_speed_sorter,
        engine_intro_date_sorter,
        engine_name_sorter,
        engine_running_cost_sorter,
        engine_reliability_sorter,
        ship_engine_capacity_sorter,
    ],
    // Aircraft
    &[
        engine_number_sorter,
        engine_cost_sorter,
        engine_speed_sorter,
        engine_intro_date_sorter,
        engine_name_sorter,
        engine_running_cost_sorter,
        engine_reliability_sorter,
        aircraft_engine_cargo_sorter,
        aircraft_range_sorter,
    ],
];

/// `_engine_sort_listing`: dropdown menu strings for the vehicle sort criteria.
static ENGINE_SORT_LISTING: [&[StringID]; 4] = [
    // Trains
    &[
        STR_SORT_BY_ENGINE_ID,
        STR_SORT_BY_COST,
        STR_SORT_BY_MAX_SPEED,
        STR_SORT_BY_POWER,
        STR_SORT_BY_TRACTIVE_EFFORT,
        STR_SORT_BY_INTRO_DATE,
        STR_SORT_BY_NAME,
        STR_SORT_BY_RUNNING_COST,
        STR_SORT_BY_POWER_VS_RUNNING_COST,
        STR_SORT_BY_RELIABILITY,
        STR_SORT_BY_CARGO_CAPACITY,
    ],
    // Road vehicles
    &[
        STR_SORT_BY_ENGINE_ID,
        STR_SORT_BY_COST,
        STR_SORT_BY_MAX_SPEED,
        STR_SORT_BY_POWER,
        STR_SORT_BY_TRACTIVE_EFFORT,
        STR_SORT_BY_INTRO_DATE,
        STR_SORT_BY_NAME,
        STR_SORT_BY_RUNNING_COST,
        STR_SORT_BY_POWER_VS_RUNNING_COST,
        STR_SORT_BY_RELIABILITY,
        STR_SORT_BY_CARGO_CAPACITY,
    ],
    // Ships
    &[
        STR_SORT_BY_ENGINE_ID,
        STR_SORT_BY_COST,
        STR_SORT_BY_MAX_SPEED,
        STR_SORT_BY_INTRO_DATE,
        STR_SORT_BY_NAME,
        STR_SORT_BY_RUNNING_COST,
        STR_SORT_BY_RELIABILITY,
        STR_SORT_BY_CARGO_CAPACITY,
    ],
    // Aircraft
    &[
        STR_SORT_BY_ENGINE_ID,
        STR_SORT_BY_COST,
        STR_SORT_BY_MAX_SPEED,
        STR_SORT_BY_INTRO_DATE,
        STR_SORT_BY_NAME,
        STR_SORT_BY_RUNNING_COST,
        STR_SORT_BY_RELIABILITY,
        STR_SORT_BY_CARGO_CAPACITY,
        STR_SORT_BY_RANGE,
    ],
];

/// The place of a vehicle type in the tables above.
fn place(r#type: VehicleType) -> usize {
    usize::from(r#type.to_underlying())
}

/// `EngList_Sort`: sort all items using quick sort and given 'compare' function
fn eng_list_sort(el: &mut [GUIEngineListItem], compare: EngListSortTypeFunction, direction: bool) {
    if el.len() < 2 {
        return;
    }
    std_sort(el, |a, b| compare(a, b, direction));
}

/// `EngList_SortPartial`: sort selected range of items (on indices @
/// <begin, `begin+num_items-1`>)
fn eng_list_sort_partial(
    el: &mut [GUIEngineListItem],
    compare: EngListSortTypeFunction,
    direction: bool,
    begin: usize,
    num_items: usize,
) {
    if num_items < 2 {
        return;
    }
    native_assert!(begin < el.len());
    native_assert!(begin + num_items <= el.len());
    std_sort(&mut el[begin..begin + num_items], |a, b| {
        compare(a, b, direction)
    });
}

/// `GetCargoWeight`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original adds the weight of a cargo, a uint64_t, to a uint"
)]
fn get_cargo_weight(cap: &CargoArray, vtype: VehicleType) -> u32 {
    let mut weight = 0_u32;
    for cargo in (0..CargoType::NUM_CARGO.base()).map(CargoType::from_base) {
        let amount = cap[usize::from(cargo.base())];
        if amount != 0 {
            let cs = cargo_spec_get(cargo);
            weight = weight.wrapping_add(if vtype == VehicleType::VEH_TRAIN {
                cs.weight_of_n_units_in_train(amount)
            } else {
                cs.weight_of_n_units(amount)
            } as u32);
        }
    }
    weight
}

/// Where the lines of the details of an engine go, from top to bottom.
struct PurchaseInfo<'a> {
    /// Left edge of the text.
    left: i32,
    /// Right edge of the text.
    right: i32,
    /// The top of the next line.
    y: i32,
    /// The engine.
    e: EngineRef,
    /// Its cost and capacity after refit.
    te: &'a TestedEngineDetails,
}

impl PurchaseInfo<'_> {
    /// `DrawString(left, right, y, GetString(string, args...))`, and go to the next line.
    fn line<const N: usize>(
        &mut self,
        string: StringID,
        args: [openttd_kernels::strings_type::StringParameterData<'_>; N],
    ) {
        let text = get_string(string, args);
        draw_string(self.left, self.right, self.y, &text, TextStyle::DEFAULT);
        self.y = self.y.wrapping_add(get_height(FontSize::FS_NORMAL));
    }

    /// `e->GetCost()`.
    fn cost(&self) -> i64 {
        get_cost(engine_capabilities(), self.e)
    }

    /// The purchase cost, with that of a refit if there is one.
    fn cost_line(&mut self) {
        let refit = self.te.cost;
        if refit != 0 {
            let cost = self.cost().saturating_add(refit);
            self.line(STR_PURCHASE_INFO_COST_REFIT, [money(cost), money(refit)]);
        } else {
            let cost = self.cost();
            self.line(STR_PURCHASE_INFO_COST, [money(cost)]);
        }
    }

    /// The purchase cost, as [`Self::cost_line`], and a speed.
    fn cost_and_speed_line(&mut self, speed: u32) {
        let refit = self.te.cost;
        let speed = velocity(speed, self.e);
        if refit != 0 {
            let cost = self.cost().saturating_add(refit);
            self.line(
                STR_PURCHASE_INFO_COST_REFIT_SPEED,
                [money(cost), money(refit), speed],
            );
        } else {
            let cost = self.cost();
            self.line(STR_PURCHASE_INFO_COST_SPEED, [money(cost), speed]);
        }
    }

    /// The maximum speed and the power of the engine.
    fn speed_and_power_line(&mut self) {
        let s = engine_capabilities();
        let speed = velocity(get_display_max_speed(s, self.e), self.e);
        let power = number(get_power(s, self.e));
        self.line(STR_PURCHASE_INFO_SPEED_POWER, [speed, power]);
    }

    /// The maximum tractive effort.
    fn max_te_line(&mut self) {
        let max_te = get_display_max_tractive_effort(engine_capabilities(), self.e);
        self.line(STR_PURCHASE_INFO_MAX_TE, [number(max_te)]);
    }

    /// The running cost in a year or a period.
    fn running_cost_line(&mut self) {
        let string = if using_wallclock_units(false) {
            STR_PURCHASE_INFO_RUNNINGCOST_PERIOD
        } else {
            STR_PURCHASE_INFO_RUNNINGCOST_YEAR
        };
        let cost = get_running_cost(engine_capabilities(), self.e);
        self.line(string, [money(cost)]);
    }

    /// A cargo, its capacity, and whether the vehicle can be refitted.
    fn capacity_line(&mut self, cargo: CargoType, capacity: u32, refittable: bool) {
        let refittable = if refittable {
            STR_PURCHASE_INFO_REFITTABLE
        } else {
            STR_EMPTY
        };
        let cargo = number(cargo.base().into());
        self.line(
            STR_PURCHASE_INFO_CAPACITY,
            [cargo, number(capacity), number(refittable.base())],
        );
    }

    /// `DrawCargoCapacityInfo`.
    fn draw_cargo_capacity_info(&mut self, refittable: bool) {
        for cs in iterate_sorted_cargo_specs() {
            let cargo_type = cs.index();
            let capacity = self.te.all_capacities[usize::from(cargo_type.base())];
            if capacity == 0 {
                continue;
            }

            self.capacity_line(cargo_type, capacity, refittable);
        }
    }

    /// `DrawRailWagonPurchaseInfo`: draw rail wagon specific details
    fn draw_rail_wagon_purchase_info(&mut self) {
        let s = engine_capabilities();
        let e = self.e;

        // Purchase cost
        self.cost_line();

        // Wagon weight - (including cargo)
        let weight = get_display_weight(s, e);
        let loaded =
            get_cargo_weight(&self.te.all_capacities, VehicleType::VEH_TRAIN).wrapping_add(weight);
        self.line(
            STR_PURCHASE_INFO_WEIGHT_CWEIGHT,
            [number(weight), number(loaded)],
        );

        // Wagon speed limit, displayed if above zero
        if settings_game().vehicle.wagon_speed_limits.get() {
            let max_speed = get_display_max_speed(s, e);
            if max_speed > 0 {
                self.line(STR_PURCHASE_INFO_SPEED, [velocity(max_speed, e)]);
            }
        }

        // Running cost
        if e.rail_veh_info().running_cost_class() != Price::INVALID_PRICE {
            self.running_cost_line();
        }
    }

    /// `DrawRailEnginePurchaseInfo`: draw locomotive specific details
    fn draw_rail_engine_purchase_info(&mut self) {
        let rvi = self.e.rail_veh_info();

        // Purchase Cost - Engine weight
        let refit = self.te.cost;
        let cost = self.cost();
        let weight = number(get_display_weight(engine_capabilities(), self.e));
        if refit != 0 {
            let cost = money(cost.saturating_add(refit));
            self.line(
                STR_PURCHASE_INFO_COST_REFIT_WEIGHT,
                [cost, money(refit), weight],
            );
        } else {
            self.line(STR_PURCHASE_INFO_COST_WEIGHT, [money(cost), weight]);
        }

        // Supported rail types
        let railtypes = rail_type_names(rvi.railtypes());
        self.line(STR_PURCHASE_INFO_RAILTYPES, [String(&railtypes)]);

        // Max speed - Engine power
        self.speed_and_power_line();

        // Max tractive effort - not applicable if old acceleration or maglev
        if settings_game().vehicle.train_acceleration_model.get() != AccelerationModel::AM_ORIGINAL
            && !is_maglev(rvi.railtypes())
        {
            self.max_te_line();
        }

        // Running cost
        if rvi.running_cost_class() != Price::INVALID_PRICE {
            self.running_cost_line();
        }

        // Powered wagons power - Powered wagons extra weight
        if rvi.pow_wag_power() != 0 {
            let power = number(rvi.pow_wag_power().into());
            let weight = number(rvi.pow_wag_weight().into());
            self.line(STR_PURCHASE_INFO_PWAGPOWER_PWAGWEIGHT, [power, weight]);
        }
    }

    /// `DrawRoadVehPurchaseInfo`: draw road vehicle specific details
    fn draw_road_veh_purchase_info(&mut self) {
        let s = engine_capabilities();

        if settings_game().vehicle.roadveh_acceleration_model.get()
            != AccelerationModel::AM_ORIGINAL
        {
            // Purchase Cost
            self.cost_line();

            // Road vehicle weight - (including cargo)
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_possible_wrap,
                reason = "`int16_t weight = e->GetDisplayWeight()`"
            )]
            let weight = get_display_weight(s, self.e) as i16;
            let loaded = get_cargo_weight(&self.te.all_capacities, VehicleType::VEH_ROAD)
                .wrapping_add_signed(weight.into());
            let weight = Integer(i64::from(weight).cast_unsigned());
            self.line(STR_PURCHASE_INFO_WEIGHT_CWEIGHT, [weight, number(loaded)]);

            // Max speed - Engine power
            self.speed_and_power_line();

            // Max tractive effort
            self.max_te_line();
        } else {
            // Purchase cost - Max speed
            self.cost_and_speed_line(get_display_max_speed(s, self.e));
        }

        // Running cost
        self.running_cost_line();
    }

    /// `DrawShipPurchaseInfo`: draw ship specific details
    fn draw_ship_purchase_info(&mut self, refittable: bool) {
        // Purchase cost - Max speed
        let raw_speed = get_display_max_speed(engine_capabilities(), self.e);
        let info = self.e.ship_veh_info();
        let speed = |is_ocean| {
            let (ocean, canal) = (info.ocean_speed_frac(), info.canal_speed_frac());
            apply_water_class_speed_frac(raw_speed, is_ocean, ocean, canal)
        };
        let ocean_speed = speed(true);
        let canal_speed = speed(false);

        if ocean_speed == canal_speed {
            self.cost_and_speed_line(ocean_speed);
        } else {
            self.cost_line();
            let ocean_speed = velocity(ocean_speed, self.e);
            self.line(STR_PURCHASE_INFO_SPEED_OCEAN, [ocean_speed]);
            let canal_speed = velocity(canal_speed, self.e);
            self.line(STR_PURCHASE_INFO_SPEED_CANAL, [canal_speed]);
        }

        // Cargo type + capacity
        self.capacity_line(self.te.cargo, self.te.capacity, refittable);

        // Running cost
        self.running_cost_line();
    }

    /// `DrawAircraftPurchaseInfo`: draw aircraft specific details in the buy window. If
    /// `refittable` is set, the aircraft can be refitted.
    fn draw_aircraft_purchase_info(&mut self, refittable: bool) {
        let s = engine_capabilities();

        // Purchase cost - Max speed
        self.cost_and_speed_line(get_display_max_speed(s, self.e));

        // Cargo capacity
        if self.te.mail_capacity > 0 {
            let mail = get_cargo_type_by_label(CargoLabel::CT_MAIL);
            self.line(
                STR_PURCHASE_INFO_AIRCRAFT_CAPACITY,
                [
                    number(self.te.cargo.base().into()),
                    number(self.te.capacity),
                    number(mail.base().into()),
                    number(self.te.mail_capacity.into()),
                ],
            );
        } else {
            // Note, if the default capacity is selected by the refit capacity
            // callback, then the capacity shown is likely to be incorrect.
            self.capacity_line(self.te.cargo, self.te.capacity, refittable);
        }

        // Running cost
        self.running_cost_line();

        // Aircraft type
        let aircraft_type = get_aircraft_type_text(self.e);
        self.line(
            STR_PURCHASE_INFO_AIRCRAFT_TYPE,
            [number(aircraft_type.base())],
        );

        // Aircraft range, if available.
        let range = get_range(s, self.e);
        if range != 0 {
            self.line(STR_PURCHASE_INFO_AIRCRAFT_RANGE, [number(range.into())]);
        }
    }
}

/// `GetNewGRFAdditionalText`: try to get the `NewGRF` engine additional text callback, of the
/// engine whose additional text to get.
fn get_newgrf_additional_text(engine: EngineID) -> Option<Vec<u8>> {
    let mut regs100 = [0_i32; 16];
    let callback = get_vehicle_callback(
        vehicle_resolver(),
        CallbackID::CBID_VEHICLE_ADDITIONAL_TEXT,
        0,
        0,
        engine,
        None,
        RegisterSpan::from(&mut regs100[..]),
    );
    if callback == CALLBACK_FAILED || callback == 0x400 {
        return None;
    }
    let grffile = EngineRef::get(engine).get_grf(shared());
    native_assert!(grffile.is_some());
    let grffile = grffile.expect("the NewGRF of the engine answered the callback");
    if callback == 0x40F {
        let string = GRFStringID::from_base(regs100[0].cast_unsigned());
        return Some(get_grf_string_with_text_stack(
            grffile,
            string,
            &regs100[1..],
        ));
    }
    if callback > 0x400 {
        error_unknown_callback_result(
            grffile.grfid(),
            CallbackID::CBID_VEHICLE_ADDITIONAL_TEXT,
            callback,
        );
        return None;
    }

    let string = GRFStringID::GRFSTR_MISC_GRF_TEXT + u32::from(callback);
    Some(get_grf_string_with_text_stack(grffile, string, &regs100))
}

/// `ShowAdditionalText`: display additional text from `NewGRF` in the purchase information window,
/// between the left and the right border of the text's bounding box and below its top border `y`.
/// Returns the bottom border.
fn show_additional_text(left: i32, right: i32, y: i32, engine: EngineID) -> i32 {
    let Some(text) = get_newgrf_additional_text(engine) else {
        return y;
    };
    let r = Rect {
        left,
        top: y,
        right,
        bottom: i32::MAX,
    };
    let style = TextStyle {
        colour: TextColour::TC_BLACK,
        ..TextStyle::DEFAULT
    };
    draw_string_multi_line(r, &text, style)
}

/// `TestedEngineDetails::FillDefaultCapacities`.
fn fill_default_capacities(this: &mut TestedEngineDetails, e: EngineRef) {
    let at = |cargo: CargoType| usize::from(cargo.base());
    this.cargo = e.get_default_cargo_type();
    if e.r#type() == VehicleType::VEH_TRAIN || e.r#type() == VehicleType::VEH_ROAD {
        this.all_capacities = get_capacity_of_articulated_parts(engine_capabilities(), e.index());
        this.capacity = this.all_capacities[at(this.cargo)];
        this.mail_capacity = 0;
    } else {
        (this.capacity, this.mail_capacity) = capacity_and_mail(e);
        this.all_capacities[at(this.cargo)] = this.capacity;
        let mail = get_cargo_type_by_label(CargoLabel::CT_MAIL);
        if is_valid_cargo_type(mail) {
            this.all_capacities[at(mail)] = this.mail_capacity.into();
        } else {
            this.mail_capacity = 0;
        }
    }
    if this.all_capacities.iter().all(|amount| *amount == 0) {
        this.cargo = CargoType::INVALID_CARGO;
    }
}

/// `static_cast<GrfSpecFeature>(GSF_TRAINS + e->type)`.
fn feature_of(e: EngineRef) -> GrfSpecFeature {
    GrfSpecFeature::from_underlying(
        GrfSpecFeature::GSF_TRAINS.to_underlying() + e.r#type().to_underlying(),
    )
}

/// `DrawVehiclePurchaseInfo`: draw the purchase info details of a vehicle at a given location, the
/// engine `engine_number`. Returns y after drawing all the text.
fn draw_vehicle_purchase_info(
    left: i32,
    right: i32,
    y: i32,
    engine_number: EngineID,
    te: &TestedEngineDetails,
) -> i32 {
    let s = engine_capabilities();
    let e = EngineRef::get(engine_number);
    let ymd = convert_date_to_ymd(e.intro_date());
    let refittable = is_articulated_vehicle_refittable(s, engine_number);
    let is_wagon = e.r#type() == VehicleType::VEH_TRAIN
        && e.rail_veh_info().railveh_type() == RailVehicleTypes::RAILVEH_WAGON;
    let mut articulated_cargo = false;
    let mut info = PurchaseInfo {
        left,
        right,
        y,
        e,
        te,
    };

    match e.r#type() {
        VehicleType::VEH_TRAIN => {
            if is_wagon {
                info.draw_rail_wagon_purchase_info();
            } else {
                info.draw_rail_engine_purchase_info();
            }
            articulated_cargo = true;
        }

        VehicleType::VEH_ROAD => {
            info.draw_road_veh_purchase_info();
            articulated_cargo = true;
        }

        VehicleType::VEH_SHIP => info.draw_ship_purchase_info(refittable),

        VehicleType::VEH_AIRCRAFT => info.draw_aircraft_purchase_info(refittable),

        _ => not_reached(),
    }

    if articulated_cargo {
        // Cargo type + capacity, or N/A
        let old_y = info.y;
        info.draw_cargo_capacity_info(refittable);

        if info.y == old_y {
            info.capacity_line(CargoType::INVALID_CARGO, 0, false);
        }
    }

    // Draw details that apply to all types except rail wagons.
    if !is_wagon {
        // Design date - Life length
        let year = |year: i32| Integer(i64::from(year).cast_unsigned());
        let life = date_to_year(get_life_length_in_days(e));
        info.line(
            STR_PURCHASE_INFO_DESIGNED_LIFE,
            [year(ymd.year.base()), year(life.base())],
        );

        // Reliability
        let reliability = to_percent16(e.reliability().into());
        info.line(STR_PURCHASE_INFO_RELIABILITY, [number(reliability)]);
    }

    let mut y = info.y;
    if refittable {
        y = show_refit_options_list(left, right, y, engine_number);
    }

    let r = Rect {
        left,
        top: y,
        right,
        bottom: i16::MAX.into(),
    };
    y = draw_badge_name_list(r, e.badges(), feature_of(e));

    // Additional text from NewGRF
    y = show_additional_text(left, right, y, engine_number);

    // The NewGRF's name which the vehicle comes from
    if settings_client().gui.show_newgrf_name.get()
        && let Some(name) = get_grf_config_name(get_grfid(s, e))
    {
        let style = TextStyle {
            colour: TextColour::TC_BLACK,
            ..TextStyle::DEFAULT
        };
        draw_string(left, right, y, &name, style);
        y = y.wrapping_add(get_height(FontSize::FS_NORMAL));
    }

    y
}

/// What [`draw_engine_list`] draws: the arguments of `DrawEngineList`.
struct EngineList<'a> {
    /// Type of vehicle (`VEH_*`)
    r#type: VehicleType,
    /// The Rect of the list
    r: Rect,
    /// What engines to draw
    eng_list: &'a [GUIEngineListItem],
    /// Scrollbar of list.
    sb: ScrollbarRef,
    /// what engine to highlight as selected, if any
    selected_id: EngineID,
    /// Whether to show the amount of engines or not
    show_count: bool,
    /// the group to list the engines of
    selected_group: GroupID,
    /// The classes of badges.
    badge_classes: GUIBadgeClassesPtr,
    /// `badge_classes.GetColumnWidths()`
    badge_column_widths: &'a [u32],
}

/// What is the same for each line of a list.
struct EngineListLayout {
    /// Whether text goes from right to left.
    rtl: bool,
    /// The company at this client.
    company: openttd_kernels::company_type::CompanyID,
    /// How far the picture extends to the left of its middle.
    sprite_left: i32,
    /// The width of a picture.
    sprite_width: i32,
    /// From the top of a line to the middle of its picture.
    sprite_y_offset: i32,
    /// The width of the circle that folds a group.
    circle_width: i32,
    /// The size of the icon of a replacement.
    replace_icon: Dimension,
    /// The width of the largest number of engines.
    count_width: i32,
}

/// `DrawEngineBadgeColumn`.
fn draw_engine_badge_column(
    r: Rect,
    column_group: i32,
    badge_classes: GUIBadgeClassesPtr,
    e: EngineRef,
    remap: openttd_kernels::gfx_type::PaletteID,
) {
    let introduction_date = e.info().base_intro();
    draw_badge_column(
        r,
        column_group,
        badge_classes,
        e.badges(),
        feature_of(e),
        introduction_date,
        remap,
    );
}

/// `static const std::array<int8_t, VehicleType::VEH_COMPANY_END> sprite_y_offsets`.
const SPRITE_Y_OFFSETS: [i8; 4] = [0, 0, -1, -1];

/// `DrawEngineList`: engine drawing loop
fn draw_engine_list(list: &EngineList<'_>) {
    let visible = &list.eng_list[list.sb.visible_range(list.eng_list.len())];
    let dim = widget_dimensions();

    let rtl = current_text_dir() == TextDirection::TD_RTL;
    let step_size = get_engine_list_height(list.r#type).cast_signed();
    let cell = get_vehicle_image_cell_size(list.r#type, EngineImageType::EIT_PURCHASE);
    let sprite_left = cell.extend_left.cast_signed();
    let sprite_right = cell.extend_right.cast_signed();
    let folded = get_scaled_sprite_size(SPR_CIRCLE_FOLDED).width;
    let unfolded = get_scaled_sprite_size(SPR_CIRCLE_UNFOLDED).width;
    let company = local_company(shared());

    let mut ir = list
        .r
        .with_height(step_size, false)
        .shrink_across(dim.matrix, RectPadding::ZERO);
    let sprite_y_offset = scale_sprite_trad(SPRITE_Y_OFFSETS[place(list.r#type)].into())
        .wrapping_add(ir.height() / 2);

    let mut replace_icon = Dimension {
        width: 0,
        height: 0,
    };
    let mut count_width = 0;
    if list.show_count {
        (replace_icon, _) = get_sprite_size(SPR_GROUP_REPLACE_ACTIVE, gui_zoom());

        let mut biggest_num_engines = 0;
        for item in visible {
            let num_engines =
                get_group_num_engines(groups(), company, list.selected_group, item.engine_id);
            biggest_num_engines = biggest_num_engines.max(num_engines);
        }

        let biggest = get_string(STR_JUST_COMMA, [number(biggest_num_engines)]);
        count_width = get_string_bounding_box(&biggest, FontSize::FS_SMALL)
            .width
            .cast_signed();
    }

    let layout = EngineListLayout {
        rtl,
        company,
        sprite_left,
        sprite_width: sprite_left.wrapping_add(sprite_right),
        sprite_y_offset,
        circle_width: folded.max(unfolded).cast_signed(),
        replace_icon,
        count_width,
    };
    for item in visible {
        draw_engine_list_item(list, &layout, item, ir);
        ir = ir.translate(0, step_size);
    }
}

/// Draw the lines that connect an engine with the group it is in, whose text is in `textr`.
fn draw_tree_lines(layout: &EngineListLayout, item: &GUIEngineListItem, ir: Rect, textr: Rect) {
    let dim = widget_dimensions();
    let rtl = layout.rtl;
    let linecolour = get_colour_gradient(Colours::COLOUR_ORANGE, ColourShade::SHADE_NORMAL);
    let line_width = i32::from(dim.fullbevel.top);
    let circle_width = layout.circle_width;
    let offset = if rtl { -circle_width } else { circle_width } / 2;
    let level_width = if rtl {
        -dim.hsep_indent
    } else {
        dim.hsep_indent
    };
    let has_bit = |lvl: u8| {
        1_u16
            .checked_shl(lvl.into())
            .is_some_and(|bit| item.level_mask & bit != 0)
    };
    let line = |x, y, x2, y2| gfx_draw_line(x, y, x2, y2, linecolour, line_width, 0);

    // Draw tree continuation lines.
    let mut tx = if rtl { ir.right } else { ir.left }.wrapping_add(offset);
    for lvl in 1..=item.indent {
        if has_bit(lvl) {
            line(tx, ir.top, tx, ir.bottom);
        }
        if lvl < item.indent {
            tx = tx.wrapping_add(level_width);
        }
    }
    // Draw our node in the tree.
    let ycentre = centre_bounds(textr.top, textr.bottom, line_width);
    if !has_bit(item.indent) {
        line(tx, ir.top, tx, ycentre);
    }
    let end = tx.wrapping_add(offset) - if rtl { -1 } else { 1 };
    line(tx, ycentre, end, ycentre);
}

/// Draw the line of an engine in the list, in `ir`.
fn draw_engine_list_item(
    list: &EngineList<'_>,
    layout: &EngineListLayout,
    item: &GUIEngineListItem,
    ir: Rect,
) {
    let dim = widget_dimensions();
    let (rtl, company) = (layout.rtl, layout.company);
    let e = EngineRef::get(item.engine_id);

    let indent = i32::from(item.indent).wrapping_mul(dim.hsep_indent);
    let has_variants = item.flags.test(EngineDisplayFlag::HasVariants);
    let is_folded = item.flags.test(EngineDisplayFlag::IsFolded);
    let shaded = item.flags.test(EngineDisplayFlag::Shaded);

    let textr = ir.shrink(dim.matrix);
    let mut tr = ir.indent(indent, rtl);

    if item.indent > 0 {
        draw_tree_lines(layout, item, ir, textr);
    }

    if has_variants {
        let fr = tr.with_width(layout.circle_width, rtl);
        let circle = if is_folded {
            SPR_CIRCLE_FOLDED
        } else {
            SPR_CIRCLE_UNFOLDED
        };
        let fr = fr.with_y(textr.top, textr.bottom);
        draw_sprite_ignore_padding(circle, PAL_NONE, fr, StringAlignment::SA_CENTER);
    }

    tr = tr.indent(layout.circle_width.wrapping_add(dim.hsep_normal), rtl);

    // Note: num_engines is only used in the autoreplace GUI, so it is correct to use _local_company here.
    let num_engines = get_group_num_engines(groups(), company, list.selected_group, item.engine_id);
    let pal = if list.show_count && num_engines == 0 {
        PALETTE_CRASH
    } else {
        get_engine_palette(item.engine_id, company)
    };

    let badge_column_width = |column: usize| {
        let width = list.badge_column_widths.get(column).copied();
        width.filter(|width| *width > 0).map(u32::cast_signed)
    };
    let badge_column = |br, column| {
        draw_engine_badge_column(br, column, list.badge_classes, e, pal);
    };

    if let Some(width) = badge_column_width(0) {
        badge_column(tr.with_width(width, rtl), 0);
        tr = tr.indent(width, rtl);
    }

    let sprite_x = tr
        .with_width(layout.sprite_width, rtl)
        .left
        .wrapping_add(layout.sprite_left);
    draw_vehicle_engine(&EnginePicture {
        left: list.r.left,
        right: list.r.right,
        preferred_x: sprite_x,
        y: tr.top.wrapping_add(layout.sprite_y_offset),
        engine: item.engine_id,
        pal,
        image_type: EngineImageType::EIT_PURCHASE,
    });

    tr = tr.indent(layout.sprite_width.wrapping_add(dim.hsep_wide), rtl);

    if let Some(width) = badge_column_width(1) {
        badge_column(tr.with_width(width, rtl), 1);
        tr = tr.indent(width, rtl);
    }

    if list.show_count {
        tr = draw_engine_count(list, layout, item, textr, tr, num_engines);
    }

    if let Some(width) = badge_column_width(2) {
        let br = tr.with_width(width, !rtl).indent(dim.hsep_wide, rtl);
        badge_column(br, 2);
        tr = tr.indent(width, !rtl);
    }

    let hidden = e.company_hidden().test(company);
    let str = if hidden {
        STR_HIDDEN_ENGINE_NAME
    } else {
        STR_ENGINE_NAME
    };
    let tc = if item.engine_id == list.selected_id {
        TextColour::TC_WHITE
    } else if hidden || shaded {
        TextColour::TC_GREY
            .with(TextColour::TC_FORCED)
            .with(TextColour::TC_NO_SHADE)
    } else {
        TextColour::TC_BLACK
    };

    // If the count is visible then this is part of in-use autoreplace list.
    let context = if list.show_count {
        EngineNameContext::AutoreplaceVehicleInUse
    } else {
        EngineNameContext::PurchaseList
    };
    let engine_name = pack_engine_name_d_param(item.engine_id, context, item.indent.into());
    let normal_text_y_offset = (textr.height() - get_height(FontSize::FS_NORMAL)) / 2;
    draw_string(
        tr.left,
        tr.right,
        textr.top.wrapping_add(normal_text_y_offset),
        &get_string(str, [Integer(engine_name)]),
        TextStyle {
            colour: tc,
            ..TextStyle::DEFAULT
        },
    );
}

/// Draw the number of engines at the end of what is left of a line, `tr`, and the icon of a
/// replacement if there is one. Returns what is left then.
fn draw_engine_count(
    list: &EngineList<'_>,
    layout: &EngineListLayout,
    item: &GUIEngineListItem,
    textr: Rect,
    tr: Rect,
    num_engines: u32,
) -> Rect {
    let dim = widget_dimensions();
    let end = !layout.rtl;
    let replace_width = layout.replace_icon.width.cast_signed();
    // Rect for replace-protection icon.
    let rr = tr.with_width(replace_width, end);
    let tr = tr.indent(replace_width.wrapping_add(dim.hsep_normal), end);
    // Rect for engine type count text.
    let cr = tr.with_width(layout.count_width, end);
    let tr = tr.indent(layout.count_width.wrapping_add(dim.hsep_normal), end);

    let small_text_y_offset = textr.height() - get_height(FontSize::FS_SMALL);
    draw_string(
        cr.left,
        cr.right,
        textr.top.wrapping_add(small_text_y_offset),
        &get_string(STR_JUST_COMMA, [number(num_engines)]),
        TextStyle {
            colour: TextColour::TC_BLACK,
            align: StringAlignment::SA_RIGHT.with(StringAlignment::SA_FORCE),
            underline: false,
            fontsize: FontSize::FS_SMALL,
        },
    );

    let company = CompanyRef::from_id(layout.company);
    if engine_has_replacement_for_company(company, item.engine_id, list.selected_group) {
        let pal = if num_engines == 0 {
            PALETTE_CRASH
        } else {
            PAL_NONE
        };
        draw_sprite_ignore_padding(
            SPR_GROUP_REPLACE_ACTIVE,
            pal,
            rr,
            StringAlignment::SA_CENTER,
        );
    }
    tr
}

/// `DisplayVehicleSortDropDown`: display the dropdown for the vehicle sort criteria. `w` is the
/// parent window (holds the dropdown button), `vehicle_type` the vehicle type being sorted,
/// `selected` the currently selected sort criterium and `button` the widget button.
fn display_vehicle_sort_drop_down(
    w: WindowRef,
    vehicle_type: VehicleType,
    selected: i32,
    button: WidgetID,
) {
    let vehicle = &settings_game().vehicle;
    let mut hidden_mask = 0_u32;
    // Disable sorting by power or tractive effort when the original acceleration model for road vehicles is being used.
    if vehicle_type == VehicleType::VEH_ROAD
        && vehicle.roadveh_acceleration_model.get() == AccelerationModel::AM_ORIGINAL
    {
        hidden_mask |= 1 << 3; // power
        hidden_mask |= 1 << 4; // tractive effort
        hidden_mask |= 1 << 8; // power by running costs
    }
    // Disable sorting by tractive effort when the original acceleration model for trains is being used.
    if vehicle_type == VehicleType::VEH_TRAIN
        && vehicle.train_acceleration_model.get() == AccelerationModel::AM_ORIGINAL
    {
        hidden_mask |= 1 << 4; // tractive effort
    }
    let strings = ENGINE_SORT_LISTING[place(vehicle_type)];
    show_drop_down_menu(w, strings, selected, button, 0, hidden_mask, 0);
}

/// The tree of a list of engines while it is built, in storage that the caller gives.
struct EngineTree<'a> {
    /// The storage.
    dst: &'a mut [GUIEngineListItem],
    /// How many items it has.
    len: usize,
}

impl EngineTree<'_> {
    /// `dst.emplace_back(...)`.
    fn push(&mut self, item: GUIEngineListItem) {
        self.dst[self.len] = item;
        self.len += 1;
    }

    /// The recursive part of `GUIEngineListAddChildren`, for the current tree parent and the
    /// current tree indentation level.
    fn add_children(&mut self, src: &[GUIEngineListItem], parent: EngineID, indent: u8) {
        for item in src {
            if item.variant_id != parent || item.engine_id == parent {
                continue;
            }

            let last_variant = EngineRef::get(item.engine_id).display_last_variant();
            let mut flags = item.flags;
            let mut shown = item.engine_id;
            if last_variant != EngineID::Invalid {
                flags = flags.reset(EngineDisplayFlag::Shaded);
                shown = last_variant;
            }
            self.push(GUIEngineListItem::new(shown, item.engine_id, flags, indent));

            // Add variants if not folded
            if item.flags.test(EngineDisplayFlag::HasVariants)
                && !item.flags.test(EngineDisplayFlag::IsFolded)
            {
                let level = indent.wrapping_add(1);
                // Add this engine again as a child
                if !item.flags.test(EngineDisplayFlag::Shaded) {
                    self.push(GUIEngineListItem::new(
                        item.engine_id,
                        item.engine_id,
                        EngineDisplayFlags::EMPTY,
                        level,
                    ));
                }
                self.add_children(src, item.engine_id, level);
            }
        }
    }
}

/// `GUIEngineListAddChildren`: add children to GUI engine list to build a hierarchical tree of the
/// source list `src` in `dst`. Returns how many items it has.
///
/// `dst` has room for two items for each engine of `src`: an engine is there once, and gets a line
/// below its parent and at most another one below itself.
fn gui_engine_list_add_children(dst: &mut [GUIEngineListItem], src: &[GUIEngineListItem]) -> usize {
    let mut tree = EngineTree { dst, len: 0 };
    tree.add_children(src, EngineID::Invalid, 0);
    let len = tree.len;

    // Hierarchy is complete, traverse in reverse to find where indentation levels continue.
    let mut level_mask = 0_u16;
    for index in (1..len).rev() {
        let indent = dst[index].indent;
        let continues = indent <= dst[index - 1].indent;
        // `SB(level_mask, indent, 1, continues)`, whose shift is that of an `int`.
        let bit = level_bit(indent);
        level_mask = if continues {
            level_mask | bit
        } else {
            level_mask & !bit
        };
        dst[index - 1].level_mask = level_mask;
    }
    len
}

/// The bit of an indentation level in a mask of 16 of them.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`SB` stores its result in the uint16_t mask"
)]
const fn level_bit(indent: u8) -> u16 {
    1_u32.wrapping_shl(indent as u32) as u16
}

/// `GetEngineListHeight`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_engine_list_height(r#type: VehicleType) -> u32 {
    get_engine_list_height(r#type)
}

/// The function that sorts by a criterion.
fn sort_function(r#type: VehicleType, criterion: u8) -> EngListSortTypeFunction {
    ENGINE_SORT_FUNCTIONS[place(r#type)][usize::from(criterion)]
}

/// The items of a C++ list.
///
/// # Safety
/// `items` are `count` items that nothing else uses during `'a`, or `count` is 0.
#[expect(unsafe_code, reason = "a borrow of the caller's list")]
unsafe fn items_of<'a>(items: *mut GUIEngineListItem, count: usize) -> &'a mut [GUIEngineListItem] {
    if count == 0 {
        return &mut [];
    }
    // SAFETY: The caller's contract.
    unsafe { std::slice::from_raw_parts_mut(items, count) }
}

/// `EngList_SortPartial`, by a criterion of a vehicle type; `EngList_Sort` with the whole list.
///
/// # Safety
/// `items` are the `count` items of a list.
#[expect(unsafe_code, reason = "a C ABI export that sorts the caller's list")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_eng_list_sort(
    items: *mut GUIEngineListItem,
    count: usize,
    r#type: VehicleType,
    criterion: u8,
    direction: bool,
    begin: usize,
    num_items: usize,
) {
    // SAFETY: This function's contract, and the module's.
    let el = unsafe { items_of(items, count) };
    let compare = sort_function(r#type, criterion);
    eng_list_sort_partial(el, compare, direction, begin, num_items);
}

/// `EngList_Sort(list, TrainEnginesThenWagonsSorter)`: make engines first, and then wagons. Before
/// that it does what the original's only caller does.
///
/// # Safety
/// `items` are the `count` items of a list.
#[expect(unsafe_code, reason = "a C ABI export that sorts the caller's list")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_sort_train_engines_then_wagons(
    items: *mut GUIEngineListItem,
    count: usize,
) {
    // invalidate cached values for name sorter - engine names could change
    invalidate_name_cache();

    // SAFETY: This function's contract, and the module's.
    let el = unsafe { items_of(items, count) };
    eng_list_sort(el, train_engines_then_wagons_sorter, false);
}

/// `_engine_sort_listing[type][criterion]`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_sort_string(r#type: VehicleType, criterion: u8) -> StringID {
    ENGINE_SORT_LISTING[place(r#type)][usize::from(criterion)]
}

/// `DisplayVehicleSortDropDown`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_display_vehicle_sort_drop_down(
    w: *mut WindowRecord,
    vehicle_type: VehicleType,
    selected: i32,
    button: WidgetID,
) {
    let w = WindowRef::from_ptr(w).expect("a window opens the menu");
    display_vehicle_sort_drop_down(w, vehicle_type, selected, button);
}

/// `GUIEngineListAddChildren`.
///
/// # Safety
/// `src` are the `count` items of a list, and `dst` is another one with twice as many.
#[expect(unsafe_code, reason = "a C ABI export over the caller's lists")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_gui_engine_list_add_children(
    dst: *mut GUIEngineListItem,
    src: *mut GUIEngineListItem,
    count: usize,
) -> usize {
    // SAFETY: This function's contract, and the module's.
    let (dst, src) = unsafe { (items_of(dst, 2 * count), items_of(src, count)) };
    gui_engine_list_add_children(dst, src)
}

/// `DrawEngineList`.
///
/// # Safety
/// What `list` names lives during the call: `eng_count` items, a scrollbar, the badge classes and
/// `badge_column_count` widths.
#[expect(unsafe_code, reason = "a C ABI export that borrows its caller's list")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_engine_list(list: &NativeEngineList) {
    // SAFETY: This function's contract, and the module's.
    let (eng_list, badge_column_widths) = unsafe {
        (
            items_of(list.eng_list.cast_mut(), list.eng_count),
            list.badge_column_widths(),
        )
    };
    draw_engine_list(&EngineList {
        r#type: list.r#type,
        r: list.r,
        eng_list,
        sb: list.scrollbar(),
        selected_id: list.selected_id,
        show_count: list.show_count,
        selected_group: list.selected_group,
        badge_classes: list.badge_classes(),
        badge_column_widths,
    });
}

/// `DrawVehiclePurchaseInfo`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_draw_vehicle_purchase_info(
    left: i32,
    right: i32,
    y: i32,
    engine_number: u16,
    te: &TestedEngineDetails,
) -> i32 {
    draw_vehicle_purchase_info(left, right, y, EngineID::from_base(engine_number), te)
}

/// `TestedEngineDetails::FillDefaultCapacities`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_fill_default_capacities(te: &mut TestedEngineDetails, engine: u16) {
    fill_default_capacities(te, EngineRef::get(EngineID::from_base(engine)));
}

/// `GetNewGRFAdditionalText`, for the filter of the purchase window: give the text to `sink`.
/// Zero if there is none.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_newgrf_additional_text(
    engine: u16,
    sink: extern "C" fn(*mut std::ffi::c_void, *const u8, usize),
    target: *mut std::ffi::c_void,
) -> u8 {
    let Some(text) = get_newgrf_additional_text(EngineID::from_base(engine)) else {
        return 0;
    };
    sink(target, text.as_ptr(), text.len());
    1
}

#[cfg(test)]
mod tests {
    use super::engine_power_vs_running_cost_sorter;
    use openttd_kernels::gui_api::{
        EngineDisplayFlags, EngineID, GUIEngineListItem, Train, install_trains,
    };

    /// `EnginePowerVsRunningCostSorter` where a running cost or a quotient is 0, which no list of
    /// the scenarios tells apart. An engine that costs nothing to run comes first in ascending
    /// order, though it is said to have the higher value.
    #[test]
    fn engines_without_running_cost_or_power_have_an_order_of_their_own() {
        let train = |power, running_cost| Train {
            power,
            running_cost,
        };
        install_trains(&[
            train(100, 0),
            train(100, 10),
            train(100, 0),
            train(50, 0),
            train(0, 40),
            train(0, 90),
        ]);
        let item = |id| {
            let id = EngineID::from_base(id);
            GUIEngineListItem::new(id, EngineID::Invalid, EngineDisplayFlags::EMPTY, 0)
        };
        // Two engines, and whether the first comes before the second and the second before the
        // first, with `_engine_sort_direction` false. With true it is the other way round.
        for (a, b, before, after) in [
            (0, 1, true, false), // One without running cost.
            (0, 2, true, false), // Both, with equal power: by number.
            (0, 3, false, true), // Both, with different power.
            (4, 5, false, true), // Wagons without power: by running cost, the other way round.
        ] {
            let sorter = engine_power_vs_running_cost_sorter;
            let (a, b) = (item(a), item(b));
            let ascending = [sorter(&a, &b, false), sorter(&b, &a, false)];
            assert_eq!(ascending, [before, after], "{a:?}, {b:?}");
            let descending = [sorter(&a, &b, true), sorter(&b, &a, true)];
            assert_eq!(descending, [after, before], "{a:?}, {b:?}, reversed");
        }
    }
}
