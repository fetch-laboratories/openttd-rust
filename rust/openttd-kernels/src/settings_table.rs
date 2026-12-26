/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The callbacks of `settings_table.cpp`, which the rows of [`crate::table::settings`] name, and
//! the setting commands of `settings.cpp`.
//!
//! The callbacks have the original's parameters, so what they reach is the table C++ binds once
//! for the process, before `main`. A change of a setting ([`crate::settings`]) calls them, and
//! they may change other settings.
//!
//! Contract: every entry runs under the game-state mutex on the thread that changes the
//! setting; a callback that only describes a value also runs in the crash handler. The tables
//! and the addresses in them live for the process; each field-sized load or
//! store through an address ends before the next call. No borrow of Rust state spans
//! a callback, or a window call or an error message. The map
//! is reached through an entry-local `World` whose descriptor no call these entries make resets
//! or reallocates, and a vehicle walk holds no reference across its body; no body here allocates
//! or frees a vehicle.

#[cfg(test)]
mod tests;

use crate::base_station_base;
use crate::command::PostedCommand;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company::CompanyRef;
use crate::company_func::current_company;
use crate::company_type::CompanyID;
use crate::endian_buffer::command_args;
use crate::error::{WarningLevel, show_error_message};
use crate::game_state::ServiceSlot;
use crate::gfx_func::screen::{adjust_gui_zoom, mark_whole_screen_dirty};
use crate::industrytype::NativeVec;
use crate::map_func::{Map, World};
use crate::openttd::GameMode;
use crate::order_func::get_service_interval_clamped;
use crate::order_func::{
    DEF_SERVINT_DAYS_AIRCRAFT, DEF_SERVINT_DAYS_ROADVEH, DEF_SERVINT_DAYS_SHIPS,
    DEF_SERVINT_DAYS_TRAINS, DEF_SERVINT_MINUTES_AIRCRAFT, DEF_SERVINT_MINUTES_ROADVEH,
    DEF_SERVINT_MINUTES_SHIPS, DEF_SERVINT_MINUTES_TRAINS, DEF_SERVINT_PERCENT, MAX_SERVINT_DAYS,
    MAX_SERVINT_MINUTES, MAX_SERVINT_PERCENT, MIN_SERVINT_DAYS, MIN_SERVINT_MINUTES,
    MIN_SERVINT_PERCENT,
};
use crate::pool::PoolId;
use crate::raw_field::{read_field, write_field};
use crate::script_info::ScriptInfoKind;
use crate::script_scanner::registry;
use crate::services::{ByteSpan, CommandCost, Cost};
use crate::session::game_mode;
use crate::settings::{get_company_setting_from_name, get_setting_from_name, parse_one_of_many};
use crate::settings_internal::IntSettingDesc;
use crate::settings_type::{
    TimekeepingUnits, VehicleDefaultSettings, settings_client, settings_game, settings_newgame,
};
use crate::spritecache::gfx_clear_sprite_cache;
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedString, StringID};
use crate::table::strings::{
    STR_CONFIG_SETTING_DYNAMIC_ENGINES_EXISTING_VEHICLES, STR_CONFIG_SETTING_EDGES_NOT_EMPTY,
    STR_CONFIG_SETTING_EDGES_NOT_WATER,
    STR_CONFIG_SETTING_LOCALISATION_UNITS_VELOCITY_GAMEUNITS_DAYS,
    STR_CONFIG_SETTING_LOCALISATION_UNITS_VELOCITY_GAMEUNITS_SECS,
    STR_CONFIG_SETTING_LOCALISATION_UNITS_VELOCITY_IMPERIAL,
    STR_CONFIG_SETTING_LOCALISATION_UNITS_VELOCITY_KNOTS,
    STR_CONFIG_SETTING_LOCALISATION_UNITS_VELOCITY_METRIC,
    STR_CONFIG_SETTING_LOCALISATION_UNITS_VELOCITY_SI, STR_CONFIG_SETTING_TOO_HIGH_MOUNTAIN,
    STR_WARNING_NO_SUITABLE_AI,
};
use crate::tile_map::{set_tile_height, set_tile_type, tile_height_in};
use crate::tile_type::TileType;
use crate::timer_game_calendar::CalendarTime;
use crate::timer_game_economy::{EconomyDate, EconomyYear, using_wallclock_units};
use crate::town_type::TownFounding;
use crate::vehicle::VehicleRef;
use crate::vehicle_type::{AccelerationModel, VehicleType};
use crate::window_func::{
    close_window_by_class, close_window_by_id, invalidate_window_classes_data,
    invalidate_window_data, set_window_classes_dirty,
};
use crate::window_type::{WindowClass, WindowNumber};
use crate::witness::{self, hit};
use std::ffi::c_void;

/// `IntSettingDesc::GetRange`'s `{min, max}` result, for C++.
#[repr(C)]
pub struct Range {
    /// The setting's minimum.
    pub min: i32,
    /// The setting's maximum.
    pub max: u32,
}

crate::abi::service_table! {
    fn abi_service_table;
    /// What the setting callbacks and commands reach: the owners' tables, and the original
    /// bodies that are still C++.
    "OpenTTDSettingServices" ["settings_services"] => pub struct Services {
        /// `BuildLandLegend()`.
        pub build_land_legend: extern "C" fn(),
        /// The clocks' table.
        pub clock: &'static crate::timer_game_common::ClockServices = &crate::test_tables::CLOCK,
        /// The company table.
        pub company: &'static crate::company::Services = &crate::test_tables::COMPANY,
        /// `ConstrainAllViewportsZoom()`.
        pub constrain_all_viewports_zoom: extern "C" fn(),
        /// The engine-loading table.
        pub engines: &'static crate::engine_loading::Services = &crate::engine_loading::Services::TEST_TABLE,
        /// The network lifecycle's table.
        pub network: &'static crate::network_lifecycle::Services = &crate::network_lifecycle::Services::TEST_TABLE,
        /// `NetworkServerSendConfigUpdate()`.
        pub network_server_send_config_update: extern "C" fn(),
        /// `NetworkUpdateClientName(client_name)`.
        pub network_update_client_name: extern "C" fn(ByteSpan),
        /// `NetworkUpdateServerGameType()`.
        pub network_update_server_game_type: extern "C" fn(),
        /// `NetworkValidateClientName(client_name)` of a `NativeVec<u8>`, which may change the name.
        pub network_validate_client_name: extern "C" fn(*mut c_void) -> u8,
        /// `NetworkValidateServerName(server_name)` of a `NativeVec<u8>`, which may change the name.
        pub network_validate_server_name: extern "C" fn(*mut c_void) -> u8,
        /// `PositionMainToolbar(nullptr)`.
        pub position_main_toolbar: extern "C" fn(),
        /// `PositionNetworkChatWindow(nullptr)`.
        pub position_network_chat_window: extern "C" fn(),
        /// `PositionNewsMessage(nullptr)`.
        pub position_news_message: extern "C" fn(),
        /// `PositionStatusbar(nullptr)`.
        pub position_statusbar: extern "C" fn(),
        /// `ResetSignalVariant()`.
        pub reset_signal_variant: extern "C" fn(),
        /// `SaveToConfig()`.
        pub save_to_config: extern "C" fn(),
        /// The link graph schedule's table.
        pub schedule: &'static crate::linkgraph_schedule::Services = &crate::linkgraph_schedule::Services::TEST_TABLE,
        /// The session's table.
        pub session: extern "C" fn() -> &'static crate::session::Services,
        /// The shared table.
        pub shared: &'static crate::services::Services = &crate::test_tables::SHARED,
        /// The vehicle transaction table.
        pub transactions: &'static crate::vehicle_transactions::TransactionServices = &crate::test_tables::VEHICLE_TRANSACTION,
        /// `UpdateAllTownVirtCoords()`.
        pub update_all_town_virt_coords: extern "C" fn(),
    }
}

/// The table C++ binds.
pub(crate) static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// The bound table.
#[expect(unsafe_code, reason = "reads the bound native table")]
pub(crate) fn services() -> &'static Services {
    // SAFETY: The module's contract: bound before `main`, for the process.
    unsafe { SERVICES.table() }
}

/// Bind the table for the process.
#[expect(unsafe_code, reason = "exports the binding under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_bind(table: *const Services) {
    SERVICES.exchange(table);
}

/// `_networking`.
pub(crate) fn networking() -> bool {
    (services().company.finance.networking)()
}

/// `_network_server`.
pub(crate) fn network_server() -> bool {
    (services().company.network_server)()
}

/// `Vehicle::Iterate()`: each live vehicle in pool order. Each step ends before the loop body
/// runs.
#[expect(
    unsafe_code,
    reason = "walks the live vehicle pool under the module contract"
)]
fn vehicles(s: &Services) -> impl Iterator<Item = VehicleRef> {
    let pool = s.clock.scheduler().pool();
    let mut index = 0;
    std::iter::from_fn(move || {
        // SAFETY: The live vehicle pool; no loop body here allocates or frees a vehicle.
        let (id, _, v) = unsafe { crate::vehicle_base::next_vehicle(&pool, index) }?;
        index = id.index() + 1;
        Some(v)
    })
}

/// The train leaves of the movement registry.
#[expect(
    unsafe_code,
    reason = "borrows the movement registry's process-lifetime train leaves"
)]
fn train_leaves(s: &Services) -> &crate::train::Leaves {
    // SAFETY: The movement registry holds the process-lifetime train leaves.
    unsafe { &*crate::movement::table(s.shared).train }
}

/// The `vds` choice the original writes out in four bodies: the client defaults in the menu or
/// without a valid current company, otherwise the current company's defaults and the company.
fn vehicle_default_settings(s: &Services) -> (*mut VehicleDefaultSettings, Option<CompanyRef>) {
    let current_company = current_company();
    if game_mode() == GameMode::GM_MENU
        || !crate::company_base::is_valid_id(s.company, current_company)
    {
        (settings_client().vehicle_defaults(), None)
    } else {
        let c = CompanyRef::get(s.company, current_company);
        (c.vehicle_defaults(), Some(c))
    }
}

/// `ShowErrorMessage(GetEncodedString(summary_msg), {}, WL_ERROR)`, the call each refusal of
/// `settings_table.cpp` makes, with `ShowErrorMessage`'s defaults written out.
fn show_setting_error(summary_msg: crate::strings_type::StringID) {
    show_error_message(
        &get_encoded_string(summary_msg, &[]),
        &EncodedString::default(),
        WarningLevel::WL_ERROR,
        0,
        0,
        &EncodedString::default(),
        CompanyID::Invalid,
    );
}

/// `SettingTitleWallclock`: switch setting title depending on wallclock setting.
pub(crate) fn setting_title_wallclock(sd: &IntSettingDesc) -> StringID {
    wallclock_string(sd.str)
}

/// `SettingHelpWallclock`: switch setting help depending on wallclock setting.
pub(crate) fn setting_help_wallclock(sd: &IntSettingDesc) -> StringID {
    wallclock_string(sd.str_help)
}

/// `UsingWallclockUnits(_game_mode == GM_MENU) ? str + 1 : str`.
fn wallclock_string(str: StringID) -> StringID {
    if using_wallclock_units(game_mode() == GameMode::GM_MENU) {
        offset(str, 1)
    } else {
        str
    }
}

/// `str + n`.
fn offset(str: StringID, n: u32) -> StringID {
    StringID::from_base(str.base().wrapping_add(n))
}

/// `SettingsValueVelocityUnit`: setting values for velocity unit localisation.
pub(crate) fn settings_value_velocity_unit(
    _: &IntSettingDesc,
    value: i32,
) -> (StringID, Option<i32>) {
    let val = match value {
        0 => STR_CONFIG_SETTING_LOCALISATION_UNITS_VELOCITY_IMPERIAL,
        1 => STR_CONFIG_SETTING_LOCALISATION_UNITS_VELOCITY_METRIC,
        2 => STR_CONFIG_SETTING_LOCALISATION_UNITS_VELOCITY_SI,
        3 if using_wallclock_units(game_mode() == GameMode::GM_MENU) => {
            STR_CONFIG_SETTING_LOCALISATION_UNITS_VELOCITY_GAMEUNITS_SECS
        }
        3 => STR_CONFIG_SETTING_LOCALISATION_UNITS_VELOCITY_GAMEUNITS_DAYS,
        4 => STR_CONFIG_SETTING_LOCALISATION_UNITS_VELOCITY_KNOTS,
        _ => crate::services_assert::not_reached(),
    };
    (val, None)
}

/// `SettingsValueAbsolute`: a negative value has another string (the one after `strval`).
pub(crate) fn settings_value_absolute(sd: &IntSettingDesc, value: i32) -> (StringID, Option<i32>) {
    let str = offset(sd.str_val, u32::from(value >= 0));
    (str, Some(value.wrapping_abs()))
}

/// `ServiceIntervalSettingsValueText`: service Interval Settings Default Value displays the
/// correct units or as a percentage.
#[expect(
    unsafe_code,
    reason = "reads one field of the defaults record in place under the module contract"
)]
pub(crate) fn service_interval_settings_value_text(
    sd: &IntSettingDesc,
    value: i32,
) -> (StringID, Option<i32>) {
    let (vds, _) = vehicle_default_settings(services());

    let str = if value == 0 {
        offset(sd.str_val, 3)
    } else if read_field!(vds, servint_ispercent) {
        offset(sd.str_val, 2)
    } else if using_wallclock_units(game_mode() == GameMode::GM_MENU) {
        offset(sd.str_val, 1)
    } else {
        sd.str_val
    };
    (str, Some(value))
}

/// `v_PositionMainToolbar`: reposition the main toolbar as the setting changed.
pub(crate) fn v_position_main_toolbar(_: i32) {
    if game_mode() != GameMode::GM_MENU {
        (services().position_main_toolbar)();
    }
}

/// `v_PositionStatusbar`: reposition the statusbar as the setting changed.
pub(crate) fn v_position_statusbar(_: i32) {
    if game_mode() != GameMode::GM_MENU {
        let s = services();
        (s.position_statusbar)();
        (s.position_news_message)();
        (s.position_network_chat_window)();
    }
}

/// `RedrawSmallmap`: redraw the smallmap after a colour scheme change.
pub(crate) fn redraw_smallmap(_: i32) {
    let s = services();
    (s.build_land_legend)();
    (s.company.identity.build_owner_legend)();
    set_window_classes_dirty(WindowClass::WC_SMALLMAP);
}

/// `UpdateLinkgraphColours`: redraw linkgraph links after a colour scheme change.
pub(crate) fn update_linkgraph_colours(_: i32) {
    (crate::gfxinit::grf_services().linkstats_legend)();
    mark_whole_screen_dirty();
}

/// `StationSpreadChanged`.
pub(crate) fn station_spread_changed(_: i32) {
    let number = WindowNumber::from_base(0);
    invalidate_window_data(WindowClass::WC_SELECT_STATION, number, 0, false);
    invalidate_window_data(WindowClass::WC_BUILD_STATION, number, 0, false);
}

/// `UpdateConsists`.
pub(crate) fn update_consists(_: i32) {
    let s = services();
    for v in vehicles(s) {
        if v.r#type() != VehicleType::VEH_TRAIN {
            continue;
        }
        // `Train::Iterate()` yields the record as a `Train *`, with no `Train::From` assertion.
        let t = crate::train::Handle::from_record(v.0.as_ptr());
        /* Update the consist of all trains so the maximum speed is set correctly. */
        if t.is_front_engine() || t.is_free_wagon() {
            hit(witness::SETTINGS_CONSISTS);
            crate::train::consist_changed(train_leaves(s), s.shared, t, crate::train::CCF_TRACK);
        }
    }
    invalidate_window_classes_data(WindowClass::WC_BUILD_VEHICLE, 0, false);
}

/// `UpdateAllServiceInterval`: check and update if needed all vehicle service intervals.
/// `new_value` contains 0 if service intervals are in time (days or real-world minutes),
/// otherwise intervals use percents.
#[expect(
    unsafe_code,
    reason = "stores the defaults record's four fields in place under the module contract"
)]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "`VehicleDefaultSettings::servint_*` and `SetServiceInterval` take `uint16_t` from the `uint` defaults and the `int` of `CompanyServiceInterval`"
)]
pub(crate) fn update_all_service_interval(new_value: i32) {
    let s = services();
    let (vds, company) = vehicle_default_settings(s);

    if new_value != 0 {
        /* Service intervals are in percents. */
        write_field!(vds, servint_trains, DEF_SERVINT_PERCENT as u16);
        write_field!(vds, servint_roadveh, DEF_SERVINT_PERCENT as u16);
        write_field!(vds, servint_aircraft, DEF_SERVINT_PERCENT as u16);
        write_field!(vds, servint_ships, DEF_SERVINT_PERCENT as u16);
    } else if using_wallclock_units(game_mode() == GameMode::GM_MENU) {
        /* Service intervals are in minutes. */
        write_field!(vds, servint_trains, DEF_SERVINT_MINUTES_TRAINS as u16);
        write_field!(vds, servint_roadveh, DEF_SERVINT_MINUTES_ROADVEH as u16);
        write_field!(vds, servint_aircraft, DEF_SERVINT_MINUTES_AIRCRAFT as u16);
        write_field!(vds, servint_ships, DEF_SERVINT_MINUTES_SHIPS as u16);
    } else {
        /* Service intervals are in days. */
        write_field!(vds, servint_trains, DEF_SERVINT_DAYS_TRAINS as u16);
        write_field!(vds, servint_roadveh, DEF_SERVINT_DAYS_ROADVEH as u16);
        write_field!(vds, servint_aircraft, DEF_SERVINT_DAYS_AIRCRAFT as u16);
        write_field!(vds, servint_ships, DEF_SERVINT_DAYS_SHIPS as u16);
    }

    if let Some(c) = company {
        hit(witness::SETTINGS_SERVICE_DEFAULTS);
        let current_company = current_company();
        for v in vehicles(s) {
            if v.owner() == current_company
                && v.is_primary_vehicle()
                && !v.service_interval_is_custom()
            {
                hit(witness::SETTINGS_SERVICE_VEHICLE);
                let interval = crate::company::company_service_interval(Some(c), v.r#type());
                v.set_service_interval(interval as u16);
                v.set_service_interval_is_percent(new_value != 0);
            }
        }
    }

    set_window_classes_dirty(WindowClass::WC_VEHICLE_DETAILS);
}

/// `CanUpdateServiceInterval`.
#[expect(
    unsafe_code,
    reason = "reads one field of the defaults record in place under the module contract"
)]
pub(crate) fn can_update_service_interval(_: VehicleType, new_value: i32) -> bool {
    let (vds, _) = vehicle_default_settings(services());

    /* Test if the interval is valid */
    let interval = i32::from(get_service_interval_clamped(
        new_value,
        read_field!(vds, servint_ispercent),
    ));
    new_value == 0 || interval == new_value
}

/// `UpdateServiceInterval`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "`Vehicle::SetServiceInterval(uint16_t)` takes the `int32_t` setting value"
)]
pub(crate) fn update_service_interval(kind: VehicleType, new_value: i32) {
    let s = services();
    let current_company = current_company();
    if game_mode() != GameMode::GM_MENU
        && crate::company_base::is_valid_id(s.shared, current_company)
    {
        for v in vehicles(s) {
            if v.owner() == current_company
                && v.r#type() == kind
                && v.is_primary_vehicle()
                && !v.service_interval_is_custom()
            {
                hit(witness::SETTINGS_SERVICE_TYPE);
                v.set_service_interval(new_value as u16);
            }
        }
    }

    set_window_classes_dirty(WindowClass::WC_VEHICLE_DETAILS);
}

/// `GetDefaultServiceInterval`: checks if the service intervals in the settings are specified as
/// percentages and corrects the default value accordingly.
#[expect(
    unsafe_code,
    reason = "reads one field of the defaults record in place under the module contract"
)]
#[expect(
    clippy::cast_possible_wrap,
    reason = "the `order_func.h` defaults are small `uint` constants returned as `int32_t`"
)]
pub(crate) fn get_default_service_interval(sd: &IntSettingDesc, kind: VehicleType) -> i32 {
    let (vds, _) = vehicle_default_settings(services());

    if read_field!(vds, servint_ispercent) {
        return DEF_SERVINT_PERCENT as i32;
    }

    if using_wallclock_units(game_mode() == GameMode::GM_MENU) {
        return match kind {
            VehicleType::VEH_TRAIN => DEF_SERVINT_MINUTES_TRAINS as i32,
            VehicleType::VEH_ROAD => DEF_SERVINT_MINUTES_ROADVEH as i32,
            VehicleType::VEH_AIRCRAFT => DEF_SERVINT_MINUTES_AIRCRAFT as i32,
            VehicleType::VEH_SHIP => DEF_SERVINT_MINUTES_SHIPS as i32,
            _ => crate::services_assert::not_reached(),
        };
    }

    sd.def
}

/// `GetServiceIntervalRange`.
#[expect(
    unsafe_code,
    reason = "reads one field of the defaults record in place under the module contract"
)]
#[expect(
    clippy::cast_possible_wrap,
    reason = "the `order_func.h` minimums are small `uint` constants stored as the range's `int32_t`"
)]
pub(crate) fn get_service_interval_range(_: &IntSettingDesc) -> (i32, u32) {
    let (vds, _) = vehicle_default_settings(services());

    if read_field!(vds, servint_ispercent) {
        return (MIN_SERVINT_PERCENT as i32, MAX_SERVINT_PERCENT);
    }

    if using_wallclock_units(game_mode() == GameMode::GM_MENU) {
        return (MIN_SERVINT_MINUTES as i32, MAX_SERVINT_MINUTES);
    }

    (MIN_SERVINT_DAYS as i32, MAX_SERVINT_DAYS)
}

/// `TrainAccelerationModelChanged`.
pub(crate) fn train_acceleration_model_changed(_: i32) {
    let s = services();
    for v in vehicles(s) {
        if v.r#type() != VehicleType::VEH_TRAIN {
            continue;
        }
        // `Train::Iterate()` yields the record as a `Train *`, with no `Train::From` assertion.
        let t = crate::train::Handle::from_record(v.0.as_ptr());
        if t.is_front_engine() {
            hit(witness::SETTINGS_TRAIN_ACCELERATION);
            t.set_cached_max_curve_speed(crate::train::get_curve_speed_limit(
                train_leaves(s),
                s.shared,
                t,
            ));
            crate::train::update_acceleration(t);
        }
    }

    /* These windows show acceleration values only when realistic acceleration is on. They must be redrawn after a setting change. */
    set_window_classes_dirty(WindowClass::WC_ENGINE_PREVIEW);
    invalidate_window_classes_data(WindowClass::WC_BUILD_VEHICLE, 0, false);
    set_window_classes_dirty(WindowClass::WC_VEHICLE_DETAILS);
}

/// `TrainSlopeSteepnessChanged`: this function updates the train acceleration cache after a
/// steepness change.
pub(crate) fn train_slope_steepness_changed(_: i32) {
    let s = services();
    for v in vehicles(s) {
        if v.r#type() == VehicleType::VEH_TRAIN && v.is_front_engine() {
            hit(witness::SETTINGS_SLOPE);
            crate::ground_vehicle::cargo_changed(train_leaves(s).physics, v);
        }
    }
}

/// `RoadVehAccelerationModelChanged`: this function updates realistic acceleration caches when
/// the setting "Road vehicle acceleration model" is set.
pub(crate) fn road_veh_acceleration_model_changed(_: i32) {
    let s = services();
    if settings_game().vehicle.roadveh_acceleration_model.get() != AccelerationModel::AM_ORIGINAL {
        for v in vehicles(s) {
            if v.r#type() == VehicleType::VEH_ROAD && v.is_front_engine() {
                hit(witness::SETTINGS_ROAD_ACCELERATION);
                crate::ground_vehicle::cargo_changed(train_leaves(s).physics, v);
            }
        }
    }

    /* These windows show acceleration values only when realistic acceleration is on. They must be redrawn after a setting change. */
    set_window_classes_dirty(WindowClass::WC_ENGINE_PREVIEW);
    invalidate_window_classes_data(WindowClass::WC_BUILD_VEHICLE, 0, false);
    set_window_classes_dirty(WindowClass::WC_VEHICLE_DETAILS);
}

/// `RoadVehSlopeSteepnessChanged`: this function updates the road vehicle acceleration cache
/// after a steepness change.
pub(crate) fn road_veh_slope_steepness_changed(_: i32) {
    let s = services();
    for v in vehicles(s) {
        if v.r#type() == VehicleType::VEH_ROAD && v.is_front_engine() {
            hit(witness::SETTINGS_SLOPE);
            crate::ground_vehicle::cargo_changed(train_leaves(s).physics, v);
        }
    }
}

/// `TownFoundingChanged`.
pub(crate) fn town_founding_changed(_: i32) {
    let number = WindowNumber::from_base(0);
    if game_mode() != GameMode::GM_EDITOR
        && settings_game().economy.found_town.get() == TownFounding::TF_FORBIDDEN
    {
        close_window_by_id(WindowClass::WC_FOUND_TOWN, number, true, 0);
    } else {
        invalidate_window_data(WindowClass::WC_FOUND_TOWN, number, 0, false);
    }
}

/// `ZoomMinMaxChanged`.
pub(crate) fn zoom_min_max_changed(_: i32) {
    (services().constrain_all_viewports_zoom)();
    gfx_clear_sprite_cache();
    invalidate_window_classes_data(WindowClass::WC_SPRITE_ALIGNER, 0, false);
    if adjust_gui_zoom(false) {
        reinit_all_windows(true);
    }
}

/// `SpriteZoomMinChanged`.
pub(crate) fn sprite_zoom_min_changed(_: i32) {
    gfx_clear_sprite_cache();
    /* Force all sprites to redraw at the new chosen zoom level */
    mark_whole_screen_dirty();
}

/// `InvalidateNewGRFChangeWindows`: update any possible saveload window and delete any newgrf
/// dialogue as its widget parts might change. Reinit all windows as it allows access to the
/// newgrf debug button.
pub(crate) fn invalidate_newgrf_change_windows(_: i32) {
    invalidate_window_classes_data(WindowClass::WC_SAVELOAD, 0, false);
    close_window_by_class(WindowClass::WC_GAME_OPTIONS, 0);
    reinit_all_windows(false);
}

/// `InvalidateCompanyLiveryWindow`.
pub(crate) fn invalidate_company_livery_window(_: i32) {
    invalidate_window_classes_data(WindowClass::WC_COMPANY_COLOUR, -1, false);
    crate::vehicle_base::reset_vehicle_colour_map(&services().clock.scheduler().pool());
}

/// `DifficultyNoiseChange`.
#[expect(
    unsafe_code,
    reason = "calls the station owner's `UpdateAirportsNoise` with its process-lifetime table"
)]
pub(crate) fn difficulty_noise_change(_: i32) {
    let s = services();
    if game_mode() == GameMode::GM_NORMAL {
        hit(witness::SETTINGS_NOISE);
        // SAFETY: The shared registry returns the process-lifetime station command table.
        unsafe { crate::station_cmd::update_airports_noise((s.shared.station_commands)()) };
        if settings_game().economy.station_noise_level.get() {
            invalidate_window_classes_data(WindowClass::WC_TOWN_VIEW, 0, false);
        }
    }
}

/// `MaxNoAIsChange`.
#[expect(unsafe_code, reason = "reads the live scanner of the AIs")]
pub(crate) fn max_no_ais_change(_: i32) {
    let settings = if game_mode() == GameMode::GM_MENU {
        settings_newgame()
    } else {
        settings_game()
    };
    // SAFETY: A setting changes only while the scanner of the AIs exists; the borrow ends here.
    let no_ais = || unsafe { &(*registry(ScriptInfoKind::AI_INFO)).info_list }.is_empty();
    if settings.difficulty.max_no_competitors.get() != 0
        && no_ais()
        && (!networking() || network_server())
    {
        show_error_message(
            &get_encoded_string(STR_WARNING_NO_SUITABLE_AI, &[]),
            &EncodedString::default(),
            WarningLevel::WL_CRITICAL,
            0,
            0,
            &EncodedString::default(),
            CompanyID::Invalid,
        );
    }

    invalidate_window_classes_data(WindowClass::WC_GAME_OPTIONS, 0, false);
}

/// `CheckRoadSide`: check whether the road side may be changed. Returns true if the road side may
/// be changed.
pub(crate) fn check_road_side(_: &mut i32) -> bool {
    let s = services();
    let allowed = game_mode() == GameMode::GM_MENU
        || !crate::road_cmd::road_vehicles_are_built(vehicles(s).map(VehicleRef::r#type));
    if !allowed {
        hit(witness::SETTINGS_ROAD_SIDE_REFUSED);
    }
    allowed
}

/// `ConvertLandscape`: conversion callback for `_gameopt_settings_game.landscape`. It converts (or
/// try) between old values and the new ones, without losing initial setting of the user.
pub(crate) fn convert_landscape(value: &[u8]) -> Option<u32> {
    /* try with the old values */
    const OLD_LANDSCAPE_VALUES: [&[u8]; 4] = [b"normal", b"hilly", b"desert", b"candy"];
    parse_one_of_many(value, &OLD_LANDSCAPE_VALUES)
}

/// `CheckFreeformEdges`.
pub(crate) fn check_freeform_edges(new_value: &mut i32) -> bool {
    let s = services();
    if game_mode() == GameMode::GM_MENU {
        return true;
    }
    if *new_value != 0 {
        let map = s.shared.map();
        for v in vehicles(s) {
            if v.r#type() != VehicleType::VEH_SHIP {
                continue;
            }
            /* Check if there is a ship on the northern border. */
            if map.tile_x(v.tile()) == 0 || map.tile_y(v.tile()) == 0 {
                hit(witness::SETTINGS_EDGES_OCCUPIED);
                show_setting_error(STR_CONFIG_SETTING_EDGES_NOT_EMPTY);
                return false;
            }
        }
        for st in base_station_base::BaseStation::iterate(s.shared) {
            /* Check if there is a non-deleted buoy on the northern border. */
            if base_station_base::is_in_use(st)
                && (map.tile_x(base_station_base::xy(st)) == 0
                    || map.tile_y(base_station_base::xy(st)) == 0)
            {
                hit(witness::SETTINGS_EDGES_OCCUPIED);
                show_setting_error(STR_CONFIG_SETTING_EDGES_NOT_EMPTY);
                return false;
            }
        }
    } else {
        let w = World::new(s.shared);
        let map = w.dimensions;
        let max_y = Map::max_y(w.size_y());
        for i in 0..map.max_x() {
            if tile_height_in(&w, map.tile_xy(i, 1)) != 0 {
                hit(witness::SETTINGS_EDGES_NOT_WATER);
                show_setting_error(STR_CONFIG_SETTING_EDGES_NOT_WATER);
                return false;
            }
        }
        for i in 1..map.max_x() {
            if !w.is_tile_type(map.tile_xy(i, max_y - 1), TileType::MP_WATER)
                || tile_height_in(&w, map.tile_xy(1, max_y)) != 0
            {
                hit(witness::SETTINGS_EDGES_NOT_WATER);
                show_setting_error(STR_CONFIG_SETTING_EDGES_NOT_WATER);
                return false;
            }
        }
        for i in 0..max_y {
            if tile_height_in(&w, map.tile_xy(1, i)) != 0 {
                hit(witness::SETTINGS_EDGES_NOT_WATER);
                show_setting_error(STR_CONFIG_SETTING_EDGES_NOT_WATER);
                return false;
            }
        }
        for i in 1..max_y {
            if !w.is_tile_type(map.tile_xy(map.max_x() - 1, i), TileType::MP_WATER)
                || tile_height_in(&w, map.tile_xy(map.max_x(), i)) != 0
            {
                hit(witness::SETTINGS_EDGES_NOT_WATER);
                show_setting_error(STR_CONFIG_SETTING_EDGES_NOT_WATER);
                return false;
            }
        }
    }
    true
}

/// `UpdateFreeformEdges`.
pub(crate) fn update_freeform_edges(new_value: i32) {
    let s = services();
    if game_mode() == GameMode::GM_MENU {
        return;
    }

    let w = World::new(s.shared);
    let map = w.dimensions;
    let freeform_edges = || settings_game().construction.freeform_edges.get();
    if new_value != 0 {
        hit(witness::SETTINGS_EDGES_VOID);
        for x in 0..map.size_x() {
            crate::void_map::make_void(&w, map.tile_xy(x, 0), freeform_edges);
        }
        for y in 0..w.size_y() {
            crate::void_map::make_void(&w, map.tile_xy(0, y), freeform_edges);
        }
    } else {
        hit(witness::SETTINGS_EDGES_WATER);
        /* Make tiles at the border water again. */
        for i in 0..map.max_x() {
            set_tile_height(&w, map.tile_xy(i, 0), 0);
            set_tile_type(&w, map.tile_xy(i, 0), TileType::MP_WATER, freeform_edges);
        }
        for i in 0..Map::max_y(w.size_y()) {
            set_tile_height(&w, map.tile_xy(0, i), 0);
            set_tile_type(&w, map.tile_xy(0, i), TileType::MP_WATER, freeform_edges);
        }
    }
    mark_whole_screen_dirty();
}

/// `CheckDynamicEngines`: changing the setting "allow multiple `NewGRF` sets" is not allowed if
/// there are vehicles.
pub(crate) fn check_dynamic_engines(_: &mut i32) -> bool {
    if game_mode() == GameMode::GM_MENU {
        return true;
    }

    if !crate::engine_loading::reset_to_current_newgrf_config(services().engines) {
        hit(witness::SETTINGS_DYNAMIC_REFUSED);
        show_setting_error(STR_CONFIG_SETTING_DYNAMIC_ENGINES_EXISTING_VEHICLES);
        return false;
    }

    true
}

/// `CheckMaxHeightLevel`.
pub(crate) fn check_max_height_level(new_value: &mut i32) -> bool {
    let mode = game_mode();
    if mode == GameMode::GM_NORMAL {
        return false;
    }
    if mode != GameMode::GM_EDITOR {
        return true;
    }

    /* Check if at least one mountain on the map is higher than the new value.
     * If yes, disallow the change. */
    let w = World::new(services().shared);
    for t in Map::iterate(w.types.count()) {
        // `(int32_t)TileHeight(t)` of a byte height.
        #[expect(
            clippy::cast_possible_wrap,
            reason = "`(int32_t)TileHeight(t)` in `CheckMaxHeightLevel`; a height is one byte"
        )]
        if tile_height_in(&w, t) as i32 > *new_value {
            hit(witness::SETTINGS_HEIGHT_REFUSED);
            show_setting_error(STR_CONFIG_SETTING_TOO_HIGH_MOUNTAIN);
            /* Return old, unchanged value */
            return false;
        }
    }

    true
}

/// `StationCatchmentChanged`.
#[expect(
    unsafe_code,
    reason = "builds the catchment context over the shared registry's process-lifetime table"
)]
pub(crate) fn station_catchment_changed(_: i32) {
    let s = services();
    hit(witness::SETTINGS_CATCHMENT);
    // SAFETY: The shared registry returns the process-lifetime catchment table.
    crate::station::recompute_catchment_for_all(&unsafe {
        crate::station::Ctx::new((s.shared.station_catchment)())
    });
    mark_whole_screen_dirty();
}

/// `MaxVehiclesChanged`.
pub(crate) fn max_vehicles_changed(_: i32) {
    invalidate_window_classes_data(WindowClass::WC_BUILD_TOOLBAR, 0, false);
    mark_whole_screen_dirty();
}

/// `ReplaceAsteriskWithEmptyPassword`: replace a passwords that are a literal asterisk with an
/// empty string.
pub(crate) fn replace_asterisk_with_empty_password(newval: &mut Vec<u8>) -> bool {
    if newval == b"*" {
        newval.clear();
    }
    true
}

/// `UpdateClientConfigValues`: update the game info, and send it to the clients when we are
/// running as a server.
pub(crate) fn update_client_config_values() {
    network_server_update_game_info();

    invalidate_window_data(
        WindowClass::WC_CLIENT_LIST,
        WindowNumber::from_base(0),
        0,
        false,
    );

    if network_server() {
        (services().network_server_send_config_update)();
    }
}

/// `NetworkServerUpdateGameInfo`.
pub(crate) fn network_server_update_game_info() {
    (services().network.update_game_info)();
}

/// `ChangeNetworkRestartTime`.
pub(crate) fn change_network_restart_time(reset: bool) {
    (services().network.change_restart_time)(u8::from(reset));
}

/// `NetworkUpdateServerGameType`.
pub(crate) fn network_update_server_game_type() {
    (services().network_update_server_game_type)();
}

/// `NetworkUpdateClientName`.
pub(crate) fn network_update_client_name(client_name: &[u8]) {
    (services().network_update_client_name)(ByteSpan::of(client_name));
}

/// `NetworkValidateClientName`.
pub(crate) fn network_validate_client_name(client_name: &mut Vec<u8>) -> bool {
    validate_name(services().network_validate_client_name, client_name)
}

/// `NetworkValidateServerName`.
pub(crate) fn network_validate_server_name(server_name: &mut Vec<u8>) -> bool {
    validate_name(services().network_validate_server_name, server_name)
}

/// Whether `validate` accepts `name`, which it may change also when it refuses.
fn validate_name(validate: extern "C" fn(*mut c_void) -> u8, name: &mut Vec<u8>) -> bool {
    let mut bytes = NativeVec::from_vec(std::mem::take(name));
    let valid = validate((&raw mut bytes).cast()) != 0;
    *name = bytes.into_vec();
    valid
}

/// `ResetSignalVariant`.
pub(crate) fn reset_signal_variant(_: i32) {
    (services().reset_signal_variant)();
}

/// `SettingsDisableElrail`.
pub(crate) fn settings_disable_elrail(new_value: i32) {
    crate::elrail::settings_disable_elrail((services().session)(), new_value);
}

/// `UpdateNewGRFConfigPalette`.
pub(crate) fn update_newgrf_config_palette(_: i32) {
    crate::newgrf_config::update_newgrf_config_palette();
}

/// `ReInitAllWindows`.
pub(crate) fn reinit_all_windows(zoom_changed: bool) {
    (crate::gfxinit::services().reinit_all_windows)(u8::from(zoom_changed));
}

/// `SetupWidgetDimensions`.
pub(crate) fn setup_widget_dimensions() {
    (crate::gfxinit::services().setup_widget_dimensions)();
}

/// `UpdateAllTownVirtCoords`.
pub(crate) fn update_all_town_virt_coords() {
    (services().update_all_town_virt_coords)();
}

/// `ChangeTimekeepingUnits`: callback for when the player changes the timekeeping units.
#[expect(
    unsafe_code,
    reason = "reads the client defaults and stores the new-game minutes in place under the module contract"
)]
#[expect(
    clippy::cast_possible_truncation,
    reason = "`minutes_per_calendar_year` is `uint16_t`; `CalendarTime::DEF_MINUTES_PER_YEAR` is 12"
)]
pub(crate) fn change_timekeeping_units(_: i32) {
    let s = services();
    /* If service intervals are in time units (calendar days or real-world minutes), reset them to the correct defaults. */
    if !read_field!(settings_client().vehicle_defaults(), servint_ispercent) {
        update_all_service_interval(0);
    }

    /* If we are using calendar timekeeping, "minutes per year" must be default. */
    if !using_wallclock_units(true) {
        settings_newgame()
            .economy
            .minutes_per_calendar_year
            .set(CalendarTime::DEF_MINUTES_PER_YEAR as u16);
    }

    invalidate_window_classes_data(WindowClass::WC_GAME_OPTIONS, 0, false);

    /* It is possible to change these units in Scenario Editor. We must set the economy date appropriately. */
    if game_mode() == GameMode::GM_EDITOR {
        hit(witness::SETTINGS_TIMEKEEPING_EDITOR);
        let (new_economy_date, new_economy_date_fract) = if using_wallclock_units(false) {
            /* If the new mode is wallclock units, set the economy year back to 1. */
            (
                crate::timer_game_economy::convert_ymd_to_date(EconomyYear::from_base(1), 0, 1),
                0,
            )
        } else {
            /* If the new mode is calendar units, sync the economy year with the calendar year. */
            (
                EconomyDate::from_base(crate::timer_game_common::calendar_date().base()),
                crate::timer_game_common::calendar_date_fract(),
            )
        };

        /* If you open a savegame as a scenario, there may already be link graphs and/or vehicles. These use economy date. */
        crate::linkgraph_schedule::shift_dates(
            s.schedule,
            new_economy_date - crate::timer_game_common::economy_date(),
        );
        for v in vehicles(s) {
            v.shift_dates(new_economy_date - crate::timer_game_common::economy_date());
        }

        /* Only change the date after changing cached values above. */
        crate::timer_game_economy::set_date(new_economy_date, new_economy_date_fract);
    }
}

/// `ChangeMinutesPerYear`: callback after the player changes the minutes per year. `new_value`
/// is the intended new value of the setting, used for clamping.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "`minutes_per_calendar_year = clamped` stores the `int` in the `uint16_t` setting"
)]
pub(crate) fn change_minutes_per_year(new_value: i32) {
    /* We don't allow setting Minutes Per Year below default, unless it's to 0 for frozen calendar time. */
    if new_value < CalendarTime::DEF_MINUTES_PER_YEAR {
        hit(witness::SETTINGS_MINUTES_CLAMPED);
        /* If the new value is 1, we're probably at 0 and trying to increase the value, so we should jump up to default. */
        let clamped = if new_value == 1 {
            CalendarTime::DEF_MINUTES_PER_YEAR
        } else {
            CalendarTime::FROZEN_MINUTES_PER_YEAR
        };

        /* Override the setting with the clamped value. */
        if game_mode() == GameMode::GM_MENU {
            settings_newgame()
                .economy
                .minutes_per_calendar_year
                .set(clamped as u16);
        } else {
            settings_game()
                .economy
                .minutes_per_calendar_year
                .set(clamped as u16);
        }
    }

    /* If the setting value is not the default, force the game to use wallclock timekeeping units.
     * This can only happen in the menu, since the pre_cb ensures this setting can only be changed there, or if we're already using wallclock units.
     */
    if game_mode() == GameMode::GM_MENU
        && i32::from(settings_newgame().economy.minutes_per_calendar_year.get())
            != CalendarTime::DEF_MINUTES_PER_YEAR
        && settings_newgame().economy.timekeeping_units.get() != TimekeepingUnits::TKU_WALLCLOCK
    {
        settings_newgame()
            .economy
            .timekeeping_units
            .set(TimekeepingUnits::TKU_WALLCLOCK);
        change_timekeeping_units(0);
    }
}

/// `GetMinutesPerYearRange`: get the valid range of the "minutes per calendar year" setting.
pub(crate) fn get_minutes_per_year_range(_: &IntSettingDesc) -> (i32, u32) {
    /* Allow a non-default value only if using Wallclock timekeeping units. */
    if using_wallclock_units(game_mode() == GameMode::GM_MENU) {
        return (
            CalendarTime::FROZEN_MINUTES_PER_YEAR,
            CalendarTime::MAX_MINUTES_PER_YEAR.cast_unsigned(),
        );
    }

    (
        CalendarTime::DEF_MINUTES_PER_YEAR,
        CalendarTime::DEF_MINUTES_PER_YEAR.cast_unsigned(),
    )
}

/// `CanChangeTimetableMode`: pre-callback check when trying to change the timetable mode. This
/// is locked to Seconds when using wallclock units. Returns true if we allow changing the
/// timetable mode.
pub(crate) fn can_change_timetable_mode(_: &mut i32) -> bool {
    !using_wallclock_units(false)
}

/// Arguments of `CmdChangeSetting`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdChangeSetting<T> {
    /// The name of the setting to change.
    pub(crate) name: T,
    /// The new value for the setting.
    pub(crate) value: i32,
}

command_args!(CMD_CHANGE_SETTING: for<'a> CmdChangeSetting<&'a [u8]> { name, value });

impl PostedCommand for CmdChangeSetting<&[u8]> {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        cmd_change_setting(out, flags, *self);
    }
}

/// `CmdChangeSetting`: network-safe changing of settings (server-only). The new value is properly
/// clamped to its minimum/maximum when setting. `cost` receives `CMD_ERROR` where the original
/// returns it, and keeps the facade's `CommandCost()` otherwise.
pub(crate) fn cmd_change_setting(
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdChangeSetting<&[u8]>,
) {
    let CmdChangeSetting { name, value } = args;
    let cmd_error = |cost| {
        hit(witness::SETTINGS_COMMAND_REFUSED);
        crate::command_func::cmd_error(cost);
    };
    if name.is_empty() {
        return cmd_error(cost);
    }
    let Some(sd) = get_setting_from_name(name) else {
        return cmd_error(cost);
    };
    if !sd.save.is_currently_valid() {
        return cmd_error(cost);
    }
    if sd.int().is_none() {
        return cmd_error(cost);
    }

    if !sd.is_editable(true) {
        return cmd_error(cost);
    }

    if flags.test(DoCommandFlag::Execute) {
        hit(witness::SETTINGS_COMMAND);
        let settings = if game_mode() == GameMode::GM_MENU {
            settings_newgame()
        } else {
            settings_game()
        };
        let object = std::ptr::from_ref(settings).cast_mut().cast();
        sd.change_int_value(object, value);
    }
}

/// Arguments of `CmdChangeCompanySetting`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdChangeCompanySetting<T> {
    /// The name of the company setting to change.
    pub(crate) name: T,
    /// The new value for the setting.
    pub(crate) value: i32,
}

command_args!(CMD_CHANGE_COMPANY_SETTING: for<'a> CmdChangeCompanySetting<&'a [u8]> {
    name, value,
});

impl PostedCommand for CmdChangeCompanySetting<&[u8]> {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        cmd_change_company_setting(out, flags, *self);
    }
}

/// `CmdChangeCompanySetting`: change one of the per-company settings. The new value is properly
/// clamped to its minimum/maximum when setting. `cost` receives `CMD_ERROR` where the original
/// returns it, and keeps the facade's `CommandCost()` otherwise.
pub(crate) fn cmd_change_company_setting(
    cost: Cost<'_>,
    flags: DoCommandFlags,
    args: CmdChangeCompanySetting<&[u8]>,
) {
    let CmdChangeCompanySetting { name, value } = args;
    let cmd_error = |cost| {
        hit(witness::SETTINGS_COMMAND_REFUSED);
        crate::command_func::cmd_error(cost);
    };
    if name.is_empty() {
        return cmd_error(cost);
    }
    let Some(sd) = get_company_setting_from_name(name) else {
        return cmd_error(cost);
    };

    if sd.int().is_none() {
        return cmd_error(cost);
    }

    if flags.test(DoCommandFlag::Execute) {
        hit(witness::SETTINGS_COMPANY_COMMAND);
        let company = CompanyRef::get(services().company, current_company());
        sd.change_int_value(company.settings().cast(), value);
    }
}

/// [`cmd_change_setting`] for `CmdChangeSetting`, which passes its flags' base and the name's
/// bytes.
///
/// # Safety
/// `cost` is the facade's live native `CommandCost`; `name` denotes live bytes for this call.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_cmd_change_setting(
    cost: *mut CommandCost,
    flags: u16,
    name: ByteSpan,
    value: i32,
) {
    // SAFETY: This function's contract.
    let name = unsafe { name.bytes() };
    cmd_change_setting(
        Cost(cost, services().transactions.cost),
        DoCommandFlags::from_base(flags),
        CmdChangeSetting { name, value },
    );
}

/// [`cmd_change_company_setting`] for `CmdChangeCompanySetting`, which passes its flags' base
/// and the name's bytes.
///
/// # Safety
/// As for `openttd_rust_cmd_change_setting`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_cmd_change_company_setting(
    cost: *mut CommandCost,
    flags: u16,
    name: ByteSpan,
    value: i32,
) {
    // SAFETY: This function's contract.
    let name = unsafe { name.bytes() };
    cmd_change_company_setting(
        Cost(cost, services().transactions.cost),
        DoCommandFlags::from_base(flags),
        CmdChangeCompanySetting { name, value },
    );
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDSettingRange" ["settings"] => Range { min, max, };
}
