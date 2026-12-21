/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Simulation callbacks of `settings_table.cpp` and the setting commands of `settings.cpp`.
//!
//! Native setting descriptors stay opaque: lookup, validation and `IntSettingDesc::ChangeValue`
//! are whole native operations, and `ChangeValue` reenters these callbacks.
//!
//! Contract: every entry runs under the game-state mutex on the thread that changes the
//! setting. The tables and the addresses in them live for the process; each field-sized load or
//! store through an address ends before the next call. No borrow of Rust state spans
//! `ChangeValue`, which reenters these callbacks, or a window call or an error message. The map
//! is reached through an entry-local `World` whose descriptor no call these entries make resets
//! or reallocates, and a vehicle walk holds no reference across its body; no body here allocates
//! or frees a vehicle.

#[cfg(test)]
mod tests;

use crate::base_station_base;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company::CompanyRef;
use crate::company_type::CompanyID;
use crate::error::{WarningLevel, show_error_message};
use crate::map_func::{Map, World};
use crate::openttd::GameMode;
use crate::order_func::{
    DEF_SERVINT_DAYS_AIRCRAFT, DEF_SERVINT_DAYS_ROADVEH, DEF_SERVINT_DAYS_SHIPS,
    DEF_SERVINT_DAYS_TRAINS, DEF_SERVINT_MINUTES_AIRCRAFT, DEF_SERVINT_MINUTES_ROADVEH,
    DEF_SERVINT_MINUTES_SHIPS, DEF_SERVINT_MINUTES_TRAINS, DEF_SERVINT_PERCENT, MAX_SERVINT_DAYS,
    MAX_SERVINT_MINUTES, MAX_SERVINT_PERCENT, MIN_SERVINT_DAYS, MIN_SERVINT_MINUTES,
    MIN_SERVINT_PERCENT,
};
use crate::pool::PoolId;
use crate::raw_field::{read_field, write_field};
use crate::services::{ByteSpan, CommandCost};
use crate::session::game_mode;
use crate::settings_type::TimekeepingUnits;
use crate::strings_func::get_encoded_string;
use crate::strings_type::EncodedString;
use crate::table::strings::{
    STR_CONFIG_SETTING_DYNAMIC_ENGINES_EXISTING_VEHICLES, STR_CONFIG_SETTING_EDGES_NOT_EMPTY,
    STR_CONFIG_SETTING_EDGES_NOT_WATER, STR_CONFIG_SETTING_TOO_HIGH_MOUNTAIN,
};
use crate::tile_map::{set_tile_height, set_tile_type, tile_height_in};
use crate::tile_type::TileType;
use crate::timer_game_calendar::CalendarTime;
use crate::timer_game_economy::{EconomyDate, EconomyYear, using_wallclock_units};
use crate::vehicle::VehicleRef;
use crate::vehicle_type::{AccelerationModel, VehicleType};
use crate::window_func::{invalidate_window_classes_data, set_window_classes_dirty};
use crate::window_type::WindowClass;
use crate::witness::{self, hit};

/// Opaque native `SettingDesc`: a setting's descriptor, which C++ stores.
#[repr(C)]
pub struct SettingDesc {
    _private: [u8; 0],
}

/// Native `VehicleDefaultSettings`: default settings for vehicles, read and written in place.
#[repr(C)]
#[derive(Debug)]
#[expect(
    clippy::struct_field_names,
    reason = "matches original VehicleDefaultSettings servint_* field names"
)]
pub struct VehicleDefaults {
    /// Service intervals are in percents.
    pub servint_ispercent: bool,
    /// Service interval for trains.
    pub servint_trains: u16,
    /// Service interval for road vehicles.
    pub servint_roadveh: u16,
    /// Service interval for aircraft.
    pub servint_aircraft: u16,
    /// Service interval for ships.
    pub servint_ships: u16,
}

impl Default for VehicleDefaults {
    /// The header's member initialisers: every interval zero, in days.
    fn default() -> Self {
        Self {
            servint_ispercent: false,
            servint_trains: 0,
            servint_roadveh: 0,
            servint_aircraft: 0,
            servint_ships: 0,
        }
    }
}

/// Native `CompanySettings`: settings that can be set per company, a member of the company
/// record and `_settings_client.company`.
#[repr(C)]
#[derive(Debug)]
pub struct CompanySettings {
    /// Is autorenew enabled.
    pub engine_renew: bool,
    /// Months before/after the maximum vehicle age a vehicle should be renewed.
    pub engine_renew_months: i16,
    /// Minimum amount of money before autorenew is used.
    pub engine_renew_money: u32,
    /// Sell some wagons if after autoreplace the train is longer than before.
    pub renew_keep_length: bool,
    /// Default settings for vehicles.
    pub vehicle: VehicleDefaults,
}

impl Default for CompanySettings {
    /// The header's member initialisers: autorenew off and zero, and the default vehicle
    /// settings.
    fn default() -> Self {
        Self {
            engine_renew: false,
            engine_renew_months: 0,
            engine_renew_money: 0,
            renew_keep_length: false,
            vehicle: VehicleDefaults::default(),
        }
    }
}

/// A range callback's `{min, max}` result.
#[repr(C)]
pub struct Range {
    /// The setting's minimum.
    pub min: i32,
    /// The setting's maximum.
    pub max: u32,
}

/// What the setting callbacks and commands reach: the owners' tables, the addresses of the
/// globals they read and write in place, and the setting-descriptor leaves C++ keeps.
#[repr(C)]
pub struct Services {
    /// The clocks' table.
    pub clock: &'static crate::timer_game_common::ClockServices,
    /// The company table.
    pub company: &'static crate::company::Services,
    /// The engine-loading table.
    pub engines: &'static crate::engine_loading::Services,
    /// The link graph schedule's table.
    pub(crate) schedule: &'static crate::linkgraph_schedule::Services,
    /// The shared table.
    pub shared: &'static crate::services::Services,
    /// The vehicle transaction table.
    pub transactions: &'static crate::vehicle_transactions::TransactionServices,

    /// `&_settings_client.company.vehicle`.
    pub client_vehicle_defaults: *mut VehicleDefaults,
    /// `&_settings_newgame.economy.minutes_per_calendar_year`.
    pub newgame_minutes_per_calendar_year: *mut u16,
    /// `&_settings_newgame.economy.timekeeping_units`.
    pub newgame_timekeeping_units: *mut TimekeepingUnits,

    /// `sd->AsIntSetting()->ChangeValue(settings, value)`, `settings` being the company's
    /// `&Company::Get(company)->settings`.
    pub change_company_setting: extern "C" fn(*const SettingDesc, *mut CompanySettings, i32),
    /// `sd->AsIntSetting()->ChangeValue(&GetGameSettings(), value)`.
    pub change_game_setting: extern "C" fn(*const SettingDesc, i32),
    /// `GetCompanySettingFromName(name)`.
    pub company_setting: extern "C" fn(ByteSpan) -> *const SettingDesc,
    /// `GetSettingFromName(name)`.
    pub setting: extern "C" fn(ByteSpan) -> *const SettingDesc,
    /// `SlIsObjectCurrentlyValid(sd->save.version_from, sd->save.version_to)`.
    pub setting_current: extern "C" fn(*const SettingDesc) -> bool,
    /// `sd->IsEditable(true)`.
    pub setting_editable: extern "C" fn(*const SettingDesc) -> bool,
    /// `sd->IsIntSetting()`.
    pub setting_int: extern "C" fn(*const SettingDesc) -> bool,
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
fn vehicle_default_settings(s: &Services) -> (*mut VehicleDefaults, Option<CompanyRef>) {
    let current_company = CompanyID::from_base((s.shared.current_company)());
    if game_mode() == GameMode::GM_MENU
        || !crate::company_base::is_valid_id(s.company, current_company)
    {
        (s.client_vehicle_defaults, None)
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

/// `UpdateConsists`.
fn update_consists(s: &Services) {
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
fn update_all_service_interval(s: &Services, new_value: i32) {
    let (vds, company) = vehicle_default_settings(s);

    if new_value != 0 {
        /* Service intervals are in percents. */
        write_field!(vds, servint_trains, DEF_SERVINT_PERCENT as u16);
        write_field!(vds, servint_roadveh, DEF_SERVINT_PERCENT as u16);
        write_field!(vds, servint_aircraft, DEF_SERVINT_PERCENT as u16);
        write_field!(vds, servint_ships, DEF_SERVINT_PERCENT as u16);
    } else if using_wallclock_units(s.clock, game_mode() == GameMode::GM_MENU) {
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
        let current_company = CompanyID::from_base((s.shared.current_company)());
        let newgrf = crate::movement::table(s.shared).vehicle().newgrf();
        for v in vehicles(s) {
            if v.owner() == current_company
                && v.is_primary_vehicle()
                && !v.service_interval_is_custom()
            {
                hit(witness::SETTINGS_SERVICE_VEHICLE);
                let interval = crate::company::company_service_interval(s, Some(c), v.r#type());
                v.set_service_interval(newgrf, interval as u16);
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
fn can_update_service_interval(s: &Services, new_value: i32) -> bool {
    let (vds, _) = vehicle_default_settings(s);

    /* Test if the interval is valid */
    let interval = i32::from((s.transactions.interval_clamp)(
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
fn update_service_interval(s: &Services, kind: VehicleType, new_value: i32) {
    let current_company = (s.shared.current_company)();
    if game_mode() != GameMode::GM_MENU
        && crate::company_base::is_valid_id(
            s.shared,
            crate::company_type::CompanyID::from_base(current_company),
        )
    {
        let current_company = CompanyID::from_base(current_company);
        let newgrf = crate::movement::table(s.shared).vehicle().newgrf();
        for v in vehicles(s) {
            if v.owner() == current_company
                && v.r#type() == kind
                && v.is_primary_vehicle()
                && !v.service_interval_is_custom()
            {
                hit(witness::SETTINGS_SERVICE_TYPE);
                v.set_service_interval(newgrf, new_value as u16);
            }
        }
    }

    set_window_classes_dirty(WindowClass::WC_VEHICLE_DETAILS);
}

/// `GetDefaultServiceInterval`: checks if the service intervals in the settings are specified as
/// percentages and corrects the default value accordingly. `def` is the descriptor's `sd.def`.
#[expect(
    unsafe_code,
    reason = "reads one field of the defaults record in place under the module contract"
)]
#[expect(
    clippy::cast_possible_wrap,
    reason = "the `order_func.h` defaults are small `uint` constants returned as `int32_t`"
)]
fn get_default_service_interval(s: &Services, def: i32, kind: VehicleType) -> i32 {
    let (vds, _) = vehicle_default_settings(s);

    if read_field!(vds, servint_ispercent) {
        return DEF_SERVINT_PERCENT as i32;
    }

    if using_wallclock_units(s.clock, game_mode() == GameMode::GM_MENU) {
        return match kind {
            VehicleType::VEH_TRAIN => DEF_SERVINT_MINUTES_TRAINS as i32,
            VehicleType::VEH_ROAD => DEF_SERVINT_MINUTES_ROADVEH as i32,
            VehicleType::VEH_AIRCRAFT => DEF_SERVINT_MINUTES_AIRCRAFT as i32,
            VehicleType::VEH_SHIP => DEF_SERVINT_MINUTES_SHIPS as i32,
            _ => crate::services_assert::not_reached(),
        };
    }

    def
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
fn get_service_interval_range(s: &Services) -> Range {
    let (vds, _) = vehicle_default_settings(s);

    if read_field!(vds, servint_ispercent) {
        return Range {
            min: MIN_SERVINT_PERCENT as i32,
            max: MAX_SERVINT_PERCENT,
        };
    }

    if using_wallclock_units(s.clock, game_mode() == GameMode::GM_MENU) {
        return Range {
            min: MIN_SERVINT_MINUTES as i32,
            max: MAX_SERVINT_MINUTES,
        };
    }

    Range {
        min: MIN_SERVINT_DAYS as i32,
        max: MAX_SERVINT_DAYS,
    }
}

/// `TrainAccelerationModelChanged`.
fn train_acceleration_model_changed(s: &Services) {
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
fn train_slope_steepness_changed(s: &Services) {
    for v in vehicles(s) {
        if v.r#type() == VehicleType::VEH_TRAIN && v.is_front_engine() {
            hit(witness::SETTINGS_SLOPE);
            crate::ground_vehicle::cargo_changed(train_leaves(s).physics, v);
        }
    }
}

/// `RoadVehAccelerationModelChanged`: this function updates realistic acceleration caches when
/// the setting "Road vehicle acceleration model" is set.
fn road_veh_acceleration_model_changed(s: &Services) {
    if s.shared.settings().roadveh_acceleration_model() != AccelerationModel::AM_ORIGINAL {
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
fn road_veh_slope_steepness_changed(s: &Services) {
    for v in vehicles(s) {
        if v.r#type() == VehicleType::VEH_ROAD && v.is_front_engine() {
            hit(witness::SETTINGS_SLOPE);
            crate::ground_vehicle::cargo_changed(train_leaves(s).physics, v);
        }
    }
}

/// `DifficultyNoiseChange`.
#[expect(
    unsafe_code,
    reason = "calls the station owner's `UpdateAirportsNoise` with its process-lifetime table"
)]
fn difficulty_noise_change(s: &Services) {
    if game_mode() == GameMode::GM_NORMAL {
        hit(witness::SETTINGS_NOISE);
        // SAFETY: The shared registry returns the process-lifetime station command table.
        unsafe { crate::station_cmd::update_airports_noise((s.shared.station_commands)()) };
        if s.shared.settings().station_noise_level() {
            invalidate_window_classes_data(WindowClass::WC_TOWN_VIEW, 0, false);
        }
    }
}

/// `CheckRoadSide`: check whether the road side may be changed. Returns true if the road side may
/// be changed.
fn check_road_side(s: &Services) -> bool {
    let allowed = game_mode() == GameMode::GM_MENU
        || !crate::road_cmd::road_vehicles_are_built(vehicles(s).map(VehicleRef::r#type));
    if !allowed {
        hit(witness::SETTINGS_ROAD_SIDE_REFUSED);
    }
    allowed
}

/// `CheckFreeformEdges`.
#[expect(
    unsafe_code,
    reason = "borrows the shared registry's process-lifetime catchment and station tables"
)]
fn check_freeform_edges(s: &Services, new_value: i32) -> bool {
    if game_mode() == GameMode::GM_MENU {
        return true;
    }
    if new_value != 0 {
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
        // SAFETY: The shared registry returns the process-lifetime catchment table.
        let catchment = unsafe { &*(s.shared.station_catchment)() };
        // SAFETY: As above, for its station services.
        let stations = unsafe { &*catchment.station };
        for id in 0..(stations.pool_size)() {
            // BaseStation pool IDs are bounded by their u16 representation.
            #[expect(
                clippy::cast_possible_truncation,
                reason = "`StationID` is `uint16_t`; `BaseStation::Iterate()` stays in the pool"
            )]
            let st = (stations.get)(id as u16);
            if st.is_null() {
                continue;
            }
            /* Check if there is a non-deleted buoy on the northern border. */
            if stations.in_use(st)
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
fn update_freeform_edges(s: &Services, new_value: i32) {
    if game_mode() == GameMode::GM_MENU {
        return;
    }

    let w = World::new(s.shared);
    let map = w.dimensions;
    let freeform_edges = || s.shared.settings().freeform_edges();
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
    (s.shared.screen_dirty)();
}

/// `CheckDynamicEngines`: changing the setting "allow multiple `NewGRF` sets" is not allowed if
/// there are vehicles.
fn check_dynamic_engines(s: &Services) -> bool {
    if game_mode() == GameMode::GM_MENU {
        return true;
    }

    if !crate::engine_loading::reset_to_current_newgrf_config(s.engines) {
        hit(witness::SETTINGS_DYNAMIC_REFUSED);
        show_setting_error(STR_CONFIG_SETTING_DYNAMIC_ENGINES_EXISTING_VEHICLES);
        return false;
    }

    true
}

/// `CheckMaxHeightLevel`.
fn check_max_height_level(s: &Services, new_value: i32) -> bool {
    let mode = game_mode();
    if mode == GameMode::GM_NORMAL {
        return false;
    }
    if mode != GameMode::GM_EDITOR {
        return true;
    }

    /* Check if at least one mountain on the map is higher than the new value.
     * If yes, disallow the change. */
    let w = World::new(s.shared);
    for t in Map::iterate(w.types.count()) {
        // `(int32_t)TileHeight(t)` of a byte height.
        #[expect(
            clippy::cast_possible_wrap,
            reason = "`(int32_t)TileHeight(t)` in `CheckMaxHeightLevel`; a height is one byte"
        )]
        if tile_height_in(&w, t) as i32 > new_value {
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
fn station_catchment_changed(s: &Services) {
    hit(witness::SETTINGS_CATCHMENT);
    // SAFETY: The shared registry returns the process-lifetime catchment table.
    crate::station::recompute_catchment_for_all(&unsafe {
        crate::station::Ctx::new((s.shared.station_catchment)())
    });
    (s.shared.screen_dirty)();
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
fn change_timekeeping_units(s: &Services) {
    /* If service intervals are in time units (calendar days or real-world minutes), reset them to the correct defaults. */
    if !read_field!(s.client_vehicle_defaults, servint_ispercent) {
        update_all_service_interval(s, 0);
    }

    /* If we are using calendar timekeeping, "minutes per year" must be default. */
    if !using_wallclock_units(s.clock, true) {
        // SAFETY: The module contract; one field-sized store.
        unsafe {
            s.newgame_minutes_per_calendar_year
                .write(CalendarTime::DEF_MINUTES_PER_YEAR as u16);
        }
    }

    invalidate_window_classes_data(WindowClass::WC_GAME_OPTIONS, 0, false);

    /* It is possible to change these units in Scenario Editor. We must set the economy date appropriately. */
    if game_mode() == GameMode::GM_EDITOR {
        hit(witness::SETTINGS_TIMEKEEPING_EDITOR);
        let (new_economy_date, new_economy_date_fract) = if using_wallclock_units(s.clock, false) {
            /* If the new mode is wallclock units, set the economy year back to 1. */
            (
                crate::timer_game_economy::convert_ymd_to_date(
                    s.clock,
                    EconomyYear::from_base(1),
                    0,
                    1,
                ),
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
            (s.clock.vehicle_shift_dates)(
                v,
                (new_economy_date - crate::timer_game_common::economy_date()).base(),
            );
        }

        /* Only change the date after changing cached values above. */
        crate::timer_game_economy::set_date(s.clock, new_economy_date, new_economy_date_fract);
    }
}

/// `ChangeMinutesPerYear`: callback after the player changes the minutes per year. `new_value`
/// is the intended new value of the setting, used for clamping.
#[expect(
    unsafe_code,
    reason = "reads and stores the new-game economy settings in place under the module contract"
)]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "`minutes_per_calendar_year = clamped` stores the `int` in the `uint16_t` setting"
)]
fn change_minutes_per_year(s: &Services, new_value: i32) {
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
            // SAFETY: The module contract; one field-sized store.
            unsafe { s.newgame_minutes_per_calendar_year.write(clamped as u16) };
        } else {
            s.shared
                .settings()
                .set_minutes_per_calendar_year(clamped as u16);
        }
    }

    /* If the setting value is not the default, force the game to use wallclock timekeeping units.
     * This can only happen in the menu, since the pre_cb ensures this setting can only be changed there, or if we're already using wallclock units.
     */
    // SAFETY: The module contract; each access is one field-sized load or store.
    if game_mode() == GameMode::GM_MENU
        && i32::from(unsafe { s.newgame_minutes_per_calendar_year.read() })
            != CalendarTime::DEF_MINUTES_PER_YEAR
        && unsafe { s.newgame_timekeeping_units.read() } != TimekeepingUnits::TKU_WALLCLOCK
    {
        // SAFETY: As above.
        unsafe {
            s.newgame_timekeeping_units
                .write(TimekeepingUnits::TKU_WALLCLOCK);
        }
        change_timekeeping_units(s);
    }
}

/// `GetMinutesPerYearRange`: get the valid range of the "minutes per calendar year" setting.
fn get_minutes_per_year_range(s: &Services) -> Range {
    /* Allow a non-default value only if using Wallclock timekeeping units. */
    if using_wallclock_units(s.clock, game_mode() == GameMode::GM_MENU) {
        return Range {
            min: CalendarTime::FROZEN_MINUTES_PER_YEAR,
            max: CalendarTime::MAX_MINUTES_PER_YEAR.cast_unsigned(),
        };
    }

    Range {
        min: CalendarTime::DEF_MINUTES_PER_YEAR,
        max: CalendarTime::DEF_MINUTES_PER_YEAR.cast_unsigned(),
    }
}

/// `CanChangeTimetableMode`: pre-callback check when trying to change the timetable mode. This
/// is locked to Seconds when using wallclock units. Returns true if we allow changing the
/// timetable mode.
fn can_change_timetable_mode(s: &Services) -> bool {
    !using_wallclock_units(s.clock, false)
}

/// Arguments of `CmdChangeSetting`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdChangeSetting {
    /// The name of the setting to change.
    pub(crate) name: ByteSpan,
    /// The new value for the setting.
    pub(crate) value: i32,
}

/// `CmdChangeSetting`: network-safe changing of settings (server-only). The new value is properly
/// clamped to its minimum/maximum when setting. `cost` receives `CMD_ERROR` where the original
/// returns it, and keeps the facade's `CommandCost()` otherwise.
pub(crate) fn cmd_change_setting(
    s: &Services,
    cost: *mut CommandCost,
    flags: DoCommandFlags,
    args: CmdChangeSetting,
) {
    let CmdChangeSetting { name, value } = args;
    let cmd_error = || {
        hit(witness::SETTINGS_COMMAND_REFUSED);
        crate::command_func::cmd_error(crate::services::Cost(cost, s.transactions.cost));
    };
    if name.size == 0 {
        return cmd_error();
    }
    let sd = (s.setting)(name);

    if sd.is_null() {
        return cmd_error();
    }
    if !(s.setting_current)(sd) {
        return cmd_error();
    }
    if !(s.setting_int)(sd) {
        return cmd_error();
    }

    if !(s.setting_editable)(sd) {
        return cmd_error();
    }

    if flags.test(DoCommandFlag::Execute) {
        hit(witness::SETTINGS_COMMAND);
        (s.change_game_setting)(sd, value);
    }
}

/// Arguments of `CmdChangeCompanySetting`, in command order.
#[derive(Clone, Copy)]
pub(crate) struct CmdChangeCompanySetting {
    /// The name of the company setting to change.
    pub(crate) name: ByteSpan,
    /// The new value for the setting.
    pub(crate) value: i32,
}

/// `CmdChangeCompanySetting`: change one of the per-company settings. The new value is properly
/// clamped to its minimum/maximum when setting. `cost` receives `CMD_ERROR` where the original
/// returns it, and keeps the facade's `CommandCost()` otherwise.
pub(crate) fn cmd_change_company_setting(
    s: &Services,
    cost: *mut CommandCost,
    flags: DoCommandFlags,
    args: CmdChangeCompanySetting,
) {
    let CmdChangeCompanySetting { name, value } = args;
    let cmd_error = || {
        hit(witness::SETTINGS_COMMAND_REFUSED);
        crate::command_func::cmd_error(crate::services::Cost(cost, s.transactions.cost));
    };
    if name.size == 0 {
        return cmd_error();
    }
    let sd = (s.company_setting)(name);

    if sd.is_null() {
        return cmd_error();
    }
    if !(s.setting_int)(sd) {
        return cmd_error();
    }

    if flags.test(DoCommandFlag::Execute) {
        hit(witness::SETTINGS_COMPANY_COMMAND);
        let current_company = CompanyID::from_base((s.shared.current_company)());
        (s.change_company_setting)(
            sd,
            CompanyRef::get(s.company, current_company).settings(),
            value,
        );
    }
}

/// [`update_consists`] for `UpdateConsists`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_update_consists(s: &Services) {
    update_consists(s);
}

/// [`update_all_service_interval`] for `UpdateAllServiceInterval`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_update_all_service_interval(s: &Services, new_value: i32) {
    update_all_service_interval(s, new_value);
}

/// [`can_update_service_interval`] for `CanUpdateServiceInterval`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_can_update_service_interval_abi(
    s: &Services,
    new_value: i32,
) -> u8 {
    u8::from(can_update_service_interval(s, new_value))
}

/// [`update_service_interval`] for `UpdateServiceInterval`, which passes the type's base.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_update_service_interval(
    s: &Services,
    kind: u8,
    new_value: i32,
) {
    update_service_interval(s, VehicleType::from_underlying(kind), new_value);
}

/// [`get_default_service_interval`] for `GetDefaultServiceInterval`, which passes `sd.def` and
/// the type's base.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_default_service_interval(
    s: &Services,
    def: i32,
    kind: u8,
) -> i32 {
    get_default_service_interval(s, def, VehicleType::from_underlying(kind))
}

/// [`get_service_interval_range`] for `GetServiceIntervalRange`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_service_interval_range(s: &Services) -> Range {
    get_service_interval_range(s)
}

/// [`train_acceleration_model_changed`] for `TrainAccelerationModelChanged`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_train_acceleration_model_changed(s: &Services) {
    train_acceleration_model_changed(s);
}

/// [`train_slope_steepness_changed`] for `TrainSlopeSteepnessChanged`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_train_slope_steepness_changed(s: &Services) {
    train_slope_steepness_changed(s);
}

/// [`road_veh_acceleration_model_changed`] for `RoadVehAccelerationModelChanged`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_road_acceleration_model_changed(s: &Services) {
    road_veh_acceleration_model_changed(s);
}

/// [`road_veh_slope_steepness_changed`] for `RoadVehSlopeSteepnessChanged`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_road_slope_steepness_changed(s: &Services) {
    road_veh_slope_steepness_changed(s);
}

/// [`difficulty_noise_change`] for `DifficultyNoiseChange`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_difficulty_noise_change(s: &Services) {
    difficulty_noise_change(s);
}

/// [`check_road_side`] for `CheckRoadSide`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_check_road_side_abi(s: &Services) -> u8 {
    u8::from(check_road_side(s))
}

/// [`check_freeform_edges`] for `CheckFreeformEdges`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_check_freeform_edges_abi(
    s: &Services,
    new_value: i32,
) -> u8 {
    u8::from(check_freeform_edges(s, new_value))
}

/// [`update_freeform_edges`] for `UpdateFreeformEdges`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_update_freeform_edges(s: &Services, new_value: i32) {
    update_freeform_edges(s, new_value);
}

/// [`check_dynamic_engines`] for `CheckDynamicEngines`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_check_dynamic_engines_abi(s: &Services) -> u8 {
    u8::from(check_dynamic_engines(s))
}

/// [`check_max_height_level`] for `CheckMaxHeightLevel`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_check_max_height_level_abi(
    s: &Services,
    new_value: i32,
) -> u8 {
    u8::from(check_max_height_level(s, new_value))
}

/// [`station_catchment_changed`] for `StationCatchmentChanged`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_station_catchment_changed(s: &Services) {
    station_catchment_changed(s);
}

/// [`change_timekeeping_units`] for `ChangeTimekeepingUnits`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_change_timekeeping_units(s: &Services) {
    change_timekeeping_units(s);
}

/// [`change_minutes_per_year`] for `ChangeMinutesPerYear`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_change_minutes_per_year(s: &Services, new_value: i32) {
    change_minutes_per_year(s, new_value);
}

/// [`get_minutes_per_year_range`] for `GetMinutesPerYearRange`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_minutes_per_year_range(s: &Services) -> Range {
    get_minutes_per_year_range(s)
}

/// [`can_change_timetable_mode`] for `CanChangeTimetableMode`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_settings_can_change_timetable_mode_abi(s: &Services) -> u8 {
    u8::from(can_change_timetable_mode(s))
}

/// [`cmd_change_setting`] for `CmdChangeSetting`, which passes its flags' base and the name's
/// bytes.
///
/// # Safety
/// `cost` is the facade's live native `CommandCost`; `name` denotes live bytes for this call.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_cmd_change_setting(
    s: &Services,
    cost: *mut CommandCost,
    flags: u16,
    name: ByteSpan,
    value: i32,
) {
    cmd_change_setting(
        s,
        cost,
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
    s: &Services,
    cost: *mut CommandCost,
    flags: u16,
    name: ByteSpan,
    value: i32,
) {
    cmd_change_company_setting(
        s,
        cost,
        DoCommandFlags::from_base(flags),
        CmdChangeCompanySetting { name, value },
    );
}

crate::abi::layouts! {
    fn abi_layout;
    "VehicleDefaultSettings" ["settings"] => VehicleDefaults {
        servint_ispercent, servint_trains, servint_roadveh, servint_aircraft, servint_ships,
    };
    "CompanySettings" ["settings"] => CompanySettings {
        engine_renew, engine_renew_months, engine_renew_money, renew_keep_length, vehicle,
    };
    "OpenTTDSettingRange" ["settings"] => Range { min, max, };
    "OpenTTDSettingServices" ["settings"] => Services {
        clock,
        company,
        engines,
        schedule,
        shared,
        transactions,

        client_vehicle_defaults,
        newgame_minutes_per_calendar_year,
        newgame_timekeeping_units,

        change_company_setting,
        change_game_setting,
        company_setting,
        setting,
        setting_current,
        setting_editable,
        setting_int,
    };
}
