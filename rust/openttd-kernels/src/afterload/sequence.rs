/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `AfterLoadGame`, `InitializeWindowsAndCaches`, `StartScripts` and `ReloadNewGRFData`
//! (`saveload/afterload.cpp`): the order in which a loaded game is converted and its caches are
//! filled, each conversion behind the version gate the original gives it.
//!
//! The entries run under the game-state mutex on the thread that loads. The tables, and the
//! addresses in them, live for the process; each load or store through an address is one
//! field-sized access of a serialized global. No borrow of a record or of the map spans a
//! statement.
//!
//! An error ends the sequence at the statement that reached it and is returned as a
//! [`Failure`]; the C++ caller raises it once Rust has returned, because `SlError` enters Rust
//! again to null the pointers. What was converted before it stays converted.

use std::ffi::{CStr, c_char};
use std::num::Wrapping;

use super::{companies, vehicles};
use crate::bitmath_func::{gb_u8, has_bit, sb_u8, sb_u16};
use crate::clear_map::ClearGround;
use crate::company::{CompanyRef, add_inflation, economy, recompute_prices};
use crate::company_base::{is_valid_ai_id, is_valid_id};
use crate::company_type::{CompanyID, MAX_COMPANIES, Owner};
use crate::debug::debug;
use crate::direction_func::{reverse_diag_dir, xyns_to_diag_dir};
use crate::direction_type::Axis;
use crate::economy_type::MAX_INFLATION;
use crate::error::{WarningLevel, show_error_message};
use crate::fileio_type::AbstractFileType;
use crate::gamelog;
use crate::genworld::WorldServices;
use crate::gfx_func::load_string_width_table;
use crate::gfx_func::screen::mark_whole_screen_dirty;
use crate::gfx_type::FontSizes;
use crate::industry::INDUSTRY_POOL;
use crate::linkgraph_type::DistributionType;
use crate::map_func::{Map, World};
use crate::math::clamp;
use crate::newgrf::GrfSpecFeature;
use crate::newgrf_config::{
    GRFConfigFlag, GRFListCompatibility, GRFStatus, grfconfig, is_good_grf_config_list, list_at,
    list_len,
};
use crate::newgrf_storage::PersistentStorageRef;
use crate::object_base::OBJECT_POOL;
use crate::openttd::{GameMode, PauseMode, PauseModes};
use crate::orders::Leaves;
use crate::rail_type::RailType;
use crate::random_func;
use crate::raw_field::{read_field, write_field};
use crate::road_cmd::{CommandSlot, RoadCommandServices};
use crate::road_map::RoadTileType;
use crate::road_type::{RoadBits, RoadTramType};
use crate::saveload::misc_sl::saved_scrollpos;
use crate::saveload::station_sl::{after_load_stations, move_buoys_to_waypoints};
use crate::saveload::vehicle_sl::afterload as vehicle_sl;
use crate::saveload::{
    SaveLoadVersion, SavegameType, version_before, version_before_minor, version_before_or_at,
};
use crate::script_instance::{Raised, ScriptUnwind, Unwound};
use crate::services::Services as Shared;
use crate::session::{self, pause_mode, set_pause_mode};
use crate::settings_type::{
    GameSettings, IndustryDensity, TimekeepingUnits, old_units, old_vds, settings_client,
    settings_game, settings_newgame,
};
use crate::signs_cmd::update_all_sign_virt_coords;
use crate::station_base::Airport;
use crate::station_cmd::update_all_station_virt_coords;
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedString, StringID};
use crate::table::strings::{
    STR_ERROR_NO_TOWN_IN_SCENARIO, STR_ERROR_TOO_MANY_OBJECTS,
    STR_NETWORK_ERROR_CLIENT_NEWGRF_MISMATCH, STR_NEWGRF_COMPATIBLE_LOAD_WARNING,
    STR_NEWGRF_DISABLED_WARNING, STR_NULL,
};
use crate::texteff::update_all_text_effect_virt_coords;
use crate::tile_type::{MIN_SNOWLINE_HEIGHT, TILE_HEIGHT, TileIndex, TileType, TropicZone};
use crate::timer_game_calendar::{self, CalendarTime};
use crate::timer_game_common::{
    calendar_date, calendar_date_fract, calendar_year, economy_date, economy_date_fract,
    economy_year, set_calendar_date, set_calendar_date_fract, set_calendar_year, set_economy_date,
    set_economy_year,
};
use crate::timer_game_economy::{self, EconomyDate, EconomyTime};
use crate::timer_game_tick::DAY_TICKS;
use crate::town::record::TOWN_POOL;
use crate::town::spatial::closest_town_from_tile;
use crate::town::update_all_town_virt_coords;
use crate::town_type::{TownCargoGenMode, TownID, TownLayout};
use crate::track_type::{Track, TrackBits};
use crate::transport_type::TransportType;
use crate::vehicle::VehicleServices;
use crate::vehicle_type::AccelerationModel;
use crate::viewport::kdtree::rebuild_viewport_kdtree;
use crate::window_func::{invalidate_window_classes_data, invalidate_window_data};
use crate::window_type::{WindowClass, WindowNumber};
use crate::zoom_type::{ZOOM_BASE, ZOOM_BASE_SHIFT};

crate::abi::service_table! {
    fn abi_service_table;
    /// The tables, addresses and leaves of `AfterLoadGame` and `ReloadNewGRFData`. A leaf runs
    /// the one original call it names, into C++ that a later phase ports.
    "OpenTTDAfterLoadServices" ["afterload"] => pub struct Services {
        /// `DeleteInvalidEngineNews()`.
        pub delete_invalid_engine_news: extern "C" fn(),
        /// `InvalidateAllPickerWindows()`.
        pub invalidate_all_picker_windows: extern "C" fn(),
        /// `ResetSignalHandlers()`.
        pub reset_signal_handlers: extern "C" fn(),
        /// `_vehicle_viewport_hash.fill(nullptr)`, the viewport part of `ResetVehicleHash`.
        pub reset_vehicle_viewport_hash: extern "C" fn(),
        /// `ResetViewportAfterLoadGame()`.
        pub reset_viewport: extern "C" fn(),
        /// The road command table, for `UpdateNearestTownForRoadTiles`.
        pub road: *const RoadCommandServices,
        /// `&_savegame_type`.
        pub savegame_type: *const SavegameType => "const SavegameType *",
        /// The session's table, which names the shared, company, town, station, link graph and
        /// engine tables and the world generation's.
        pub session: *const session::Services,
        /// `ShowScriptDebugWindowIfScriptError()`.
        pub show_script_debug_window_if_script_error: extern "C" fn(),
        /// The base vehicle table, which names the scheduler's and the orders'.
        pub vehicles: *const VehicleServices,
    }
}

#[expect(
    unsafe_code,
    reason = "the process-lifetime tables and addresses C++ binds"
)]
impl Services {
    /// The session's table.
    fn session(&self) -> &session::Services {
        // SAFETY: The module's contract: C++ binds the process-lifetime table.
        unsafe { &*self.session }
    }
    /// The base vehicle table.
    fn vehicles(&self) -> &VehicleServices {
        // SAFETY: As `session`.
        unsafe { &*self.vehicles }
    }
    /// The world generation's table.
    fn world(&self) -> &WorldServices {
        // SAFETY: As `session`.
        unsafe { &*(self.session().world)() }
    }
    /// The towns' table.
    fn town(&self) -> &crate::town::Leaves {
        // SAFETY: As `session`.
        unsafe { &*self.session().town }
    }
    /// `StartupEngines()`.
    fn startup_engines(&self) {
        // SAFETY: As `session`.
        crate::engine::startup_engines(unsafe { &*self.world().engines });
    }
    /// `ResetVehicleHash()`.
    fn reset_vehicle_hash(&self) {
        // SAFETY: The scheduler table's live pool, which the reset neither fills nor empties.
        unsafe {
            crate::vehicle::occupancy::reset_vehicle_tile_hash(&self.vehicles().scheduler().pool());
        }
        (self.reset_vehicle_viewport_hash)();
    }
}
impl Services {
    /// The shared table.
    fn shared(&self) -> &Shared {
        self.session().shared()
    }
    /// The orders' table.
    fn orders(&self) -> &Leaves {
        self.vehicles().orders()
    }
    /// The engine queries' table.
    fn capabilities(&self) -> &crate::engine_capabilities::Services {
        self.session().engines().capabilities
    }
    /// `_networking`.
    fn networking(&self) -> bool {
        (self.session().company().finance.networking)()
    }
    /// `_network_server`.
    fn network_server(&self) -> bool {
        (self.session().company().network_server)()
    }
    /// `_network_dedicated`.
    fn network_dedicated(&self) -> bool {
        (self.world().dedicated)()
    }
}

/// How `AfterLoadGame` ends other than by returning true.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    /// `return false`, after `SetSaveLoadError` of the string unless it is `STR_NULL`, and the
    /// signal handlers' reset.
    ReturnFalse(StringID),
    /// `SlErrorCorrupt(msg)`, which leaves the signal handlers installed.
    Corrupt(&'static CStr),
    /// `SlError(string)`, which leaves the signal handlers installed.
    Error(StringID),
    /// A script frame raised; its exception is in the caller's slot.
    Raised,
}
impl From<&'static CStr> for Failure {
    fn from(message: &'static CStr) -> Self {
        Self::Corrupt(message)
    }
}
impl From<Raised> for Failure {
    fn from(_: Raised) -> Self {
        Self::Raised
    }
}

/// The status of an [`AfterLoadResult`]; `afterload_ffi.h` names the same values.
mod status {
    /// `return true`.
    pub(super) const DONE: u8 = 0;
    /// [`super::Failure::ReturnFalse`].
    pub(super) const RETURN_FALSE: u8 = 1;
    /// [`super::Failure::Corrupt`].
    pub(super) const CORRUPT: u8 = 2;
    /// [`super::Failure::Error`].
    pub(super) const ERROR: u8 = 3;
    /// [`super::Failure::Raised`].
    pub(super) const RAISED: u8 = 4;
}

crate::abi::shared_records! {
    fn abi_record;
    /// The boundary form of `Result<(), Failure>`.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDAfterLoadResult" ["afterload_result"] => pub struct AfterLoadResult {
        /// The message of `SlErrorCorrupt`, null for every other status.
        pub message: *const c_char => "const char *",
        /// The string of the error, `STR_NULL` for none.
        pub string: u32,
        /// An `OPENTTD_RUST_AFTER_LOAD_*` status.
        pub status: u8,
    }
}
impl From<Result<(), Failure>> for AfterLoadResult {
    fn from(result: Result<(), Failure>) -> Self {
        let (status, string, message) = match result {
            Ok(()) => (status::DONE, STR_NULL, std::ptr::null()),
            Err(Failure::ReturnFalse(string)) => (status::RETURN_FALSE, string, std::ptr::null()),
            Err(Failure::Corrupt(message)) => (status::CORRUPT, STR_NULL, message.as_ptr()),
            Err(Failure::Error(string)) => (status::ERROR, string, std::ptr::null()),
            Err(Failure::Raised) => (status::RAISED, STR_NULL, std::ptr::null()),
        };
        Self {
            message,
            string: string.base(),
            status,
        }
    }
}

/// What the C++ caller's frame lends one `AfterLoadGame`.
struct Frame<'a> {
    /// The command costs of `SLV_87`'s `ChangeTileOwner` calls.
    ownership: &'a crate::tile_owner::Context,
    /// The road command costs of `SLV_188`'s curves, built on first use.
    road: *mut CommandSlot,
    /// The exception slot of the script frames.
    unwind: *mut ScriptUnwind,
}

/// `CalendarTime::DEF_MINUTES_PER_YEAR`, as the setting stores it.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the int constant is stored into the uint16_t setting"
)]
const DEF_MINUTES_PER_YEAR: u16 = CalendarTime::DEF_MINUTES_PER_YEAR as u16;

/// `convert_currency`.
const CONVERT_CURRENCY: [u8; 23] = [
    0, 1, 12, 8, 3, 10, 14, 19, 4, 5, 9, 11, 13, 6, 17, 16, 22, 21, 7, 15, 18, 2, 20,
];

/// `UpdateCurrencies`: since savegame version 4.2 the currencies are arranged differently.
fn update_currencies(settings: &GameSettings) {
    settings
        .locale
        .currency
        .set(CONVERT_CURRENCY[usize::from(settings.locale.currency.get())]);
}

/// `UpdateRailType`.
fn update_rail_type(rt: RailType, min: RailType) -> RailType {
    if rt >= min {
        RailType::from_underlying(rt.to_underlying().wrapping_add(1))
    } else {
        rt
    }
}

/// `ClearAllCachedNames`.
fn clear_all_cached_names(s: &Shared) {
    crate::base_station_base::clear_all_station_cached_names(s);
    crate::town::record::clear_all_town_cached_names();
    crate::industry::record::clear_all_industry_cached_names();
}

/// Identify owners of persistent storage arrays.
#[expect(unsafe_code, reason = "field-sized loads of live records")]
fn identify_storage_owners(s: &Shared) {
    for i in INDUSTRY_POOL.iter() {
        // SAFETY: A live industry, whose storage is live or null; field-sized loads.
        if let Some(psa) = unsafe { PersistentStorageRef::of((*i).psa) } {
            psa.set_feature(GrfSpecFeature::GSF_INDUSTRIES);
            // SAFETY: As above.
            psa.set_tile(unsafe { (*i).location.tile });
        }
    }
    for st in crate::base_station_base::Station::iterate(s) {
        // SAFETY: A live station, whose storage is live or null.
        if let Some(psa) = unsafe { PersistentStorageRef::of(Airport::psa(st)) } {
            psa.set_feature(GrfSpecFeature::GSF_AIRPORTS);
            psa.set_tile(Airport::tile(st));
        }
    }
    for t in TOWN_POOL.iter() {
        // SAFETY: A live town, whose list nothing changes in the loop and names live storages.
        for &psa in unsafe { &(*t).psa_list }.as_slice() {
            // SAFETY: As above.
            let psa = unsafe { PersistentStorageRef::of_live(psa) };
            psa.set_feature(GrfSpecFeature::GSF_FAKE_TOWNS);
            // SAFETY: As above; one field-sized load.
            psa.set_tile(unsafe { (*t).xy });
        }
    }
}

/// `UpdateAllVirtCoords`: update the viewport coordinates of all signs.
pub(crate) fn update_all_virt_coords(s: &Shared) {
    update_all_station_virt_coords(s);
    update_all_sign_virt_coords();
    update_all_town_virt_coords(s);
    update_all_text_effect_virt_coords();
    rebuild_viewport_kdtree(s);
}

/// `UpdateAllVirtCoords`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_update_all_virt_coords() {
    update_all_virt_coords(crate::services_assert::shared());
}

/// `InitializeWindowsAndCaches`: initialization of the windows and several kinds of caches.
/// This is not done directly in [`after_load_game`] because these functions require that all
/// saveload conversions have been done. As people tend to add savegame conversion stuff after
/// the initialization of the windows and caches quite some bugs had been made. Moving this out
/// of there is both cleaner and less bug-prone.
#[expect(unsafe_code, reason = "the process-lifetime station command table")]
fn initialize_windows_and_caches(a: &Services) {
    let s = a.shared();
    let session = a.session();
    let world = a.world();

    /* Initialize windows */
    (world.reset_windows)();
    (world.setup_windows)();

    /* Update coordinates of the signs. */
    clear_all_cached_names(s);
    update_all_virt_coords(s);
    (a.reset_viewport)();

    if session.file_to_saveload_abstract() == AbstractFileType::FT_SCENARIO {
        companies::scenario_company_years(s);
    }

    /* Count number of objects per type */
    super::count_objects(&OBJECT_POOL);

    identify_storage_owners(s);
    vehicles::road_cargo_changed(a.vehicles());

    recompute_prices();

    crate::fleet::update_after_load(session.company().identity.groups);

    crate::subsidy::Services::rebuild_subsidised_source_and_destination_cache();

    /* Towns have a noise controlled number of airports system
     * So each airport's noise value must be added to the town->noise_reached value
     * Reset each town's noise_reached value to '0' before. */
    // SAFETY: The shared table returns the process-lifetime station command table.
    unsafe { crate::station_cmd::update_airports_noise((s.station_commands)()) };

    crate::train::check_trains_lengths(a.vehicles());
    (world.show_grf_error)();

    /* Rebuild the smallmap list of owners. */
    (session.company().identity.build_owner_legend)();
}

/// `StartScripts`: start the scripts.
fn start_scripts(a: &Services, unwind: *mut ScriptUnwind) -> Unwound {
    let company = a.session().company();

    /* Script debug window requires AIs to be started before trying to start GameScript. */

    /* Start the AIs. */
    for c in CompanyRef::iterate(company) {
        if is_valid_ai_id(company, c.index()) {
            crate::ai::start_new(unwind, c.index())?;
        }
    }

    /* Start the GameScript. */
    crate::game::start_new(unwind)?;

    (a.show_script_debug_window_if_script_error)();
    Ok(())
}

/// The settings a savegame older than them would otherwise take from the "new game" defaults.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "`*=` of SECONDS_PER_DAY converts back to the uint16_t settings"
)]
fn force_old_behaviour(settings: &GameSettings) {
    if version_before_minor(SaveLoadVersion::SLV_4, 2) {
        settings.station.modified_catchment.set(false);
    }
    if version_before_minor(SaveLoadVersion::SLV_6, 1) {
        settings.pf.forbid_90_deg.set(false);
    }
    if version_before(SaveLoadVersion::SLV_21) {
        settings
            .vehicle
            .train_acceleration_model
            .set(AccelerationModel::AM_ORIGINAL);
    }
    if version_before(SaveLoadVersion::SLV_90) {
        settings.vehicle.plane_speed.set(4);
    }
    if version_before(SaveLoadVersion::SLV_95) {
        settings.vehicle.dynamic_engines.set(false);
    }
    if version_before(SaveLoadVersion::SLV_96) {
        settings.economy.station_noise_level.set(false);
    }
    if version_before(SaveLoadVersion::SLV_133) {
        settings.vehicle.train_slope_steepness.set(3);
    }
    if version_before(SaveLoadVersion::SLV_134) {
        settings.economy.feeder_payment_share.set(75);
    }
    if version_before(SaveLoadVersion::SLV_138) {
        settings.vehicle.plane_crashes.set(2);
    }
    if version_before(SaveLoadVersion::SLV_139) {
        settings
            .vehicle
            .roadveh_acceleration_model
            .set(AccelerationModel::AM_ORIGINAL);
        settings.vehicle.roadveh_slope_steepness.set(7);
    }
    if version_before(SaveLoadVersion::SLV_143) {
        settings.economy.allow_town_level_crossings.set(true);
    }
    if version_before(SaveLoadVersion::SLV_159) {
        settings.vehicle.max_train_length.set(50);
        settings.construction.max_bridge_length.set(64);
        settings.construction.max_tunnel_length.set(64);
    }
    if version_before(SaveLoadVersion::SLV_166) {
        settings.economy.infrastructure_maintenance.set(false);
    }
    let mut linkgraph = settings.linkgraph.get();
    if version_before(SaveLoadVersion::SLV_183) {
        linkgraph.distribution_pax = DistributionType::DT_MANUAL;
        linkgraph.distribution_mail = DistributionType::DT_MANUAL;
        linkgraph.distribution_armoured = DistributionType::DT_MANUAL;
        linkgraph.distribution_default = DistributionType::DT_MANUAL;
    }

    if version_before(SaveLoadVersion::SLV_ENDING_YEAR) {
        settings
            .game_creation
            .ending_year
            .set(CalendarTime::DEF_END_YEAR);
    }

    /* Convert linkgraph update settings from days to seconds. */
    if version_before(SaveLoadVersion::SLV_LINKGRAPH_SECONDS) {
        linkgraph.recalc_interval =
            (i32::from(linkgraph.recalc_interval) * CalendarTime::SECONDS_PER_DAY) as u16;
        linkgraph.recalc_time =
            (i32::from(linkgraph.recalc_time) * CalendarTime::SECONDS_PER_DAY) as u16;
    }
    settings.linkgraph.set(linkgraph);
}

/// The `industry_density` statement of `SLV_58` and `SLV_160`.
fn bump_industry_density(settings: &GameSettings) {
    let density = settings.difficulty.industry_density.get().to_underlying();
    if density > 0 {
        settings
            .difficulty
            .industry_density
            .set(IndustryDensity::from_underlying(density.wrapping_add(1)));
    }
}

/// `SLV_113`: `allow_town_roads` is added, set it if `town_layout` wasn't `TL_NO_ROADS`.
fn split_town_layout(settings: &GameSettings) {
    let layout = settings.economy.town_layout.get();
    if layout.to_underlying() == 0 {
        // was TL_NO_ROADS
        settings.economy.allow_town_roads.set(false);
        settings
            .economy
            .town_layout
            .set(TownLayout::TL_BETTER_ROADS);
    } else {
        settings.economy.allow_town_roads.set(true);
        settings
            .economy
            .town_layout
            .set(TownLayout::from_underlying(layout.to_underlying() - 1));
    }
}

/// `SLV_159`: if the savegame is old (before version 100), then the value of 255 for these
/// settings did not mean "disabled". As such everything before then did reverse. To simplify
/// stuff we disable all turning around or we do not disable anything at all. So, if some
/// reversing was disabled we will keep reversing disabled, otherwise it'll be turned on.
fn convert_reverse_at_signals(settings: &GameSettings) {
    settings.pf.reverse_at_signals.set(
        version_before(SaveLoadVersion::SLV_100)
            || (settings.pf.wait_oneway_signal.get() != 255
                && settings.pf.wait_twoway_signal.get() != 255
                && settings.pf.wait_for_pbs_path.get() != 255),
    );
}

/// `SLV_164`'s snow line.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`/=` of TILE_HEIGHT converts back to the uint8_t setting"
)]
fn convert_snow_line_height(settings: &GameSettings) {
    /* This triggers only when old snow_lines were copied into the snow_line_height. */
    if version_before(SaveLoadVersion::SLV_164)
        && u32::from(settings.game_creation.snow_line_height.get())
            >= MIN_SNOWLINE_HEIGHT * TILE_HEIGHT
    {
        settings
            .game_creation
            .snow_line_height
            .set((u32::from(settings.game_creation.snow_line_height.get()) / TILE_HEIGHT) as u8);
    }
}

/// The unit settings; `old_units` is `_old_units`.
fn convert_units(settings: &GameSettings, old_units: u8) {
    if version_before(SaveLoadVersion::SLV_184) {
        /* The global units configuration is split up in multiple configurations. */
        settings.locale.units_velocity.set(clamp(old_units, 0, 2));
        settings.locale.units_power.set(clamp(old_units, 0, 2));
        settings.locale.units_weight.set(clamp(old_units, 1, 2));
        settings.locale.units_volume.set(clamp(old_units, 1, 2));
        settings.locale.units_force.set(2);
        settings.locale.units_height.set(clamp(old_units, 0, 2));
    }

    if version_before(SaveLoadVersion::SLV_VELOCITY_NAUTICAL) {
        /* Match nautical velocity with land velocity units. */
        settings
            .locale
            .units_velocity_nautical
            .set(settings.locale.units_velocity.get());
    }
}

/// `SLV_42`: the map part of the change that made bridges leave the tiles under them alone.
fn convert_bridges(s: &Shared) {
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        if super::may_have_bridge_above(&w, t) {
            w.clear_bridge_middle(t);
        }
        if w.is_bridge_tile(t) {
            convert_bridge_tile(s, &w, t);
        }
    }
}

/// [`convert_bridges`]' statements for one bridge tile.
fn convert_bridge_tile(s: &Shared, w: &World<'_>, t: TileIndex) {
    let m = &w.types;
    let m5 = World::byte(m.m5(t));
    let axis = Axis::from_underlying(gb_u8(m5, 0, 1));
    if has_bit(m5, 6) {
        // middle part
        if has_bit(m5, 5) {
            // transport route under bridge?
            if gb_u8(m5, 3, 2) == TransportType::TRANSPORT_RAIL.to_underlying() {
                w.make_rail_normal(
                    t,
                    w.owner(t),
                    if axis == Axis::AXIS_X {
                        TrackBits::TRACK_BIT_Y
                    } else {
                        TrackBits::TRACK_BIT_X
                    },
                    w.get_rail_type(t),
                );
            } else {
                let town = if w.is_tile_owner(t, Owner::OWNER_TOWN) {
                    crate::town::record::index(closest_town_from_tile(s, t, u32::MAX))
                } else {
                    TownID::Begin
                };

                /* MakeRoadNormal */
                w.set_tile_type(t, TileType::MP_ROAD);
                m.set_m2(t, town.base());
                m.set_m3(t, 0);
                let bits = if axis == Axis::AXIS_X {
                    RoadBits::ROAD_Y
                } else {
                    RoadBits::ROAD_X
                };
                m.set_m5(
                    t,
                    bits.to_underlying() | RoadTileType::Normal.to_underlying() << 6,
                );
                let mut m6 = World::byte(m.m6(t));
                sb_u8(&mut m6, 2, 4, 0);
                m.set_m6(t, m6);
                m.set_m7(t, 1 << 6);
                w.set_road_owner(t, RoadTramType::RTT_TRAM, Owner::OWNER_NONE);
            }
        } else if gb_u8(m5, 3, 2) == 0 {
            w.make_clear(t, ClearGround::CLEAR_GRASS, 3);
        } else if !w.tile_flat(t) {
            w.make_shore(t);
        } else if w.owner(t) == Owner::OWNER_WATER {
            w.make_sea(t, || settings_game().construction.freeform_edges.get());
        } else {
            make_canal(w, t);
        }
        w.set_bridge_middle(t, axis);
    } else {
        // ramp
        let north_south = gb_u8(m5, 5, 1);
        let dir = reverse_diag_dir(xyns_to_diag_dir(axis, u32::from(north_south)));
        let kind = gb_u8(m5, 1, 2);

        m.set_m5(t, 1 << 7 | kind << 2 | dir.to_underlying());
    }
}

/// `MakeCanal(t, GetTileOwner(t), Random())`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "MakeCanal takes the uint32_t Random() as its uint8_t random_bits"
)]
fn make_canal(w: &World<'_>, t: TileIndex) {
    w.make_canal(t, w.owner(t), random_func::random() as u8, || {
        settings_game().construction.freeform_edges.get()
    });
}

/// `SLV_24`: we convert the entire map from normal to elrail (so maintain "fairness").
fn convert_map_rail_types(s: &Shared, min_rail: RailType) {
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        let has_rail_type = match w.kind(t) {
            TileType::MP_RAILWAY => true,
            TileType::MP_ROAD => w.is_level_crossing(t),
            TileType::MP_STATION => w.has_station_rail(t),
            TileType::MP_TUNNELBRIDGE => {
                w.get_tunnel_bridge_transport_type(t) == TransportType::TRANSPORT_RAIL
            }
            _ => false,
        };
        if has_rail_type {
            w.set_rail_type(t, update_rail_type(w.get_rail_type(t), min_rail));
        }
    }
}

/// `SLV_126`'s inflation.
#[expect(unsafe_code, reason = "field-sized loads of the serialized economy")]
#[expect(
    clippy::cast_sign_loss,
    reason = "the int64_t quotient is stored into the uint64_t aimed_inflation"
)]
fn recompute_inflation(settings: &GameSettings) {
    /* Recompute inflation based on old unround loan limit
     * Note: Max loan is 500000. With an inflation of 4% across 170 years
     *       that results in a max loan of about 0.7 * 2^31.
     *       So taking the 16 bit fractional part into account there are plenty of bits left
     *       for unmodified savegames ...
     */
    let e = economy();
    let mut aimed_inflation = ((read_field!(e, old_max_loan_unround) << 16
        | i64::from(read_field!(e, old_max_loan_unround_fract)))
        / i64::from(settings.difficulty.max_loan.get())) as u64;

    /* ... well, just clamp it then. */
    if aimed_inflation > MAX_INFLATION {
        aimed_inflation = MAX_INFLATION;
    }

    /* Simulate the inflation, so we also get the payment inflation */
    while read_field!(e, inflation_prices) < aimed_inflation {
        if add_inflation(false) {
            break;
        }
    }
}

/// `SLV_177`: fix too high inflation rates.
#[expect(unsafe_code, reason = "field-sized accesses of the serialized economy")]
fn clamp_inflation() {
    let e = economy();
    if read_field!(e, inflation_prices) > MAX_INFLATION {
        write_field!(e, inflation_prices, MAX_INFLATION);
    }
    if read_field!(e, inflation_payment) > MAX_INFLATION {
        write_field!(e, inflation_payment, MAX_INFLATION);
    }
}

/// `SLV_141`: reset tropic zone for `VOID` tiles, they shall not have any.
fn reset_void_tropic_zones(s: &Shared) {
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        if w.is_tile_type(t, TileType::MP_VOID) {
            w.set_tropic_zone(t, TropicZone::TROPICZONE_NORMAL);
        }
    }
}

/// `SLV_149`: only buoys, oil rigs and the docks on flat tiles keep a water class.
fn clear_station_water_classes(s: &Shared) {
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        if !w.is_tile_type(t, TileType::MP_STATION) {
            continue;
        }
        let keeps = w.is_buoy(t) || w.is_oil_rig(t) || (w.is_dock(t) && w.tile_flat(t));
        if !keeps {
            w.set_water_class(t, crate::water_map::WaterClass::Invalid);
        }
    }
}

/// `SLV_165`: adjust zoom level to account for new levels.
#[expect(
    unsafe_code,
    reason = "field-sized accesses of the serialized position"
)]
fn convert_saved_scrollpos() {
    let p = saved_scrollpos();
    write_field!(p, zoom, read_field!(p, zoom) + ZOOM_BASE_SHIFT);
    write_field!(p, x, read_field!(p, x).wrapping_mul(ZOOM_BASE));
    write_field!(p, y, read_field!(p, y).wrapping_mul(ZOOM_BASE));
}

/// `SLV_MULTITRACK_LEVEL_CROSSINGS`: reset unused tree counters to reduce the savegame size.
fn reset_tree_counters(s: &Shared) {
    let w = World::new(s);
    for t in Map::iterate(w.types.count()) {
        if w.is_tile_type(t, TileType::MP_TREES) {
            let mut m2 = World::word(w.types.m2(t));
            sb_u16(&mut m2, 0, 4, 0);
            w.types.set_m2(t, m2);
        }
    }
}

/// `SLV_MULTITRACK_LEVEL_CROSSINGS`: refresh all level crossings to bar adjacent crossing
/// tiles, if needed.
fn refresh_level_crossings(a: &Services) {
    let c = a.vehicles().scheduler();
    let w = World::new(a.shared());
    for tile in Map::iterate(w.types.count()) {
        if w.is_level_crossing_tile(tile) {
            crate::train::update_level_crossing(c.train(), c.shared(), tile, false, false);
        }
    }
}

/// `SLV_AI_START_DATE`: the competitors' interval and the state of their timeout.
#[expect(unsafe_code, reason = "field-sized accesses of the serialized timeout")]
fn deduce_competitor_timeout() {
    /* For older savegames, we don't now the actual interval; so set it to the newgame value. */
    let interval = settings_newgame().difficulty.competitors_interval.get();
    settings_game()
        .difficulty
        .competitors_interval
        .set(interval);

    /* We did load the "period" of the timer, but not the fired/elapsed. We can deduce that here. */
    // SAFETY: The module's contract: the serialized timeout.
    unsafe {
        let timeout = &crate::company::NEW_COMPETITOR_TIMEOUT;
        timeout.elapsed().write(Wrapping(0));
        timeout.fired().write(timeout.period_value().read() == 0);
    }
}

/// Tell the gamelog which `NewGRF`s of the savegame are missing or replaced.
#[expect(unsafe_code, reason = "field-sized loads of the live configs")]
fn log_grf_changes() {
    for index in 0..list_len(grfconfig()) {
        let c = list_at(grfconfig(), index);
        // SAFETY: A live config of the list, which the gamelog's calls do not change.
        unsafe {
            if (*c).status == GRFStatus::GCS_NOT_FOUND {
                gamelog::grf_remove((*c).ident.grfid);
            } else if (*c).flags.test(GRFConfigFlag::Compatible) {
                gamelog::grf_compatible((*c).ident);
            }
        }
    }
}

/// `ShowErrorMessage(GetEncodedString(message), {}, WL_CRITICAL)`.
fn show_critical(message: StringID) {
    show_error_message(
        &get_encoded_string(message, &[]),
        &EncodedString::default(),
        WarningLevel::WL_CRITICAL,
        0,
        0,
        &EncodedString::default(),
        CompanyID::Invalid,
    );
}

/// `AfterLoadGame`: perform a (large) amount of savegame conversion *magic* in order to load
/// older savegames and to fill the caches for various purposes. `Ok` iff conversion went
/// without a problem.
#[expect(
    clippy::too_many_lines,
    clippy::cognitive_complexity,
    reason = "the original's one body: the order of its statements is the specification"
)]
#[expect(
    unsafe_code,
    reason = "the process-lifetime tables and addresses C++ binds, and the load's serialized globals"
)]
fn after_load_game(a: &Services, frame: &Frame<'_>) -> Result<(), Failure> {
    let session = a.session();
    let company = session.company();
    let s = a.shared();
    let settings = settings_game();
    let vs = a.vehicles();
    let orders = a.orders();

    /* The LFSR used in RunTileLoop iteration cannot have a zeroed state, make it non-zeroed. */
    let cur_tileloop_tile = crate::tile_loop::cur_tileloop_tile_storage();
    // SAFETY: The serialized cursor; field-sized accesses.
    unsafe {
        if cur_tileloop_tile.read() == 0 {
            cur_tileloop_tile.write(1);
        }
    }

    if version_before(SaveLoadVersion::SLV_98) {
        // SAFETY: The module's contract: the process-lifetime global's address.
        gamelog::oldver(unsafe { a.savegame_type.read() });
    }

    gamelog::test_revision(s);
    gamelog::test_mode();

    crate::town::spatial::rebuild_town_kdtree(s);
    crate::station::spatial::rebuild_station_kdtree(s);
    /* This needs to be done even before conversion, because some conversions will destroy objects
     * that otherwise won't exist in the tree. */
    rebuild_viewport_kdtree(s);

    /* Group hierarchy may be evaluated during conversion, so ensure its correct early on. */
    crate::fleet::update_group_children();

    if version_before(SaveLoadVersion::SLV_98) {
        gamelog::grf_add_list(grfconfig());
    }

    if version_before(SaveLoadVersion::SLV_119) {
        set_pause_mode(if pause_mode().base() == 2 {
            PauseModes::from_element(PauseMode::Normal)
        } else {
            PauseModes::default()
        });
    } else if a.network_dedicated() && pause_mode().test(PauseMode::Error) {
        debug!(
            net,
            0, "The loading savegame was paused due to an error state"
        );
        debug!(net, 0, "  This savegame cannot be used for multiplayer");
        return Err(Failure::ReturnFalse(STR_NULL));
    } else if !a.networking() || a.network_server() {
        /* If we are in singleplayer mode, i.e. not networking, and loading the
         * savegame or we are loading the savegame as network server we do
         * not want to be bothered by being paused because of the automatic
         * reason of a network server, e.g. joining clients or too few
         * active clients. Note that resetting these values for a network
         * client are very bad because then the client is going to execute
         * the game loop when the server is not, i.e. it desyncs. */
        let mut modes = pause_mode();
        modes.reset(PauseMode::ActiveClients).reset(PauseMode::Join);
        set_pause_mode(modes);
    }

    /* In very old versions, size of train stations was stored differently.
     * They had swapped width and height if station was built along the Y axis.
     * TTO and TTD used 3 bits for width/height, while OpenTTD used 4.
     * Because the data stored by TTDPatch are unusable for rail stations > 7x7,
     * recompute the width and height. Doing this unconditionally for all old
     * savegames simplifies the code. */
    if version_before(SaveLoadVersion::SLV_2) {
        super::rail_station_sizes(s);
    }

    if version_before(SaveLoadVersion::SLV_194) {
        settings.construction.map_height_limit.set(15);

        /* In old savegame versions, the heightlevel was coded in bits 0..3 of the type field */
        super::move_height_level(s);
    }

    /* in version 2.1 of the savegame, town owner was unified. */
    if version_before_minor(SaveLoadVersion::SLV_2, 1) {
        super::convert_town_owner(s);
    }

    /* from version 4.1 of the savegame, exclusive rights are stored at towns */
    if version_before_minor(SaveLoadVersion::SLV_4, 1) {
        super::update_exclusive_rights();
    }

    /* from version 4.2 of the savegame, currencies are in a different order */
    if version_before_minor(SaveLoadVersion::SLV_4, 2) {
        update_currencies(settings);
    }

    /* In old version there seems to be a problem that water is owned by
     * OWNER_NONE, not OWNER_WATER.. I can't replicate it for the current
     * (4.3) version, so I just check when versions are older, and then
     * walk through the whole map.. */
    if version_before_minor(SaveLoadVersion::SLV_4, 3) {
        super::water_owner(s);
    }

    if version_before(SaveLoadVersion::SLV_84) {
        companies::company_names(s);

        super::station_names(s);

        super::town_names();
    }

    /* From this point the old names array is cleared. */
    crate::saveload::strings_sl::reset_old_names();

    if version_before(SaveLoadVersion::SLV_106) {
        /* no station is determined by 'tile == INVALID_TILE' now (instead of '0') */
        super::no_station_tiles(s);

        /* the same applies to Company::location_of_HQ */
        companies::company_headquarters(s);
    }

    /* convert road side to my format. */
    if settings.vehicle.road_side.get() != 0 {
        settings.vehicle.road_side.set(1);
    }

    /* Check if all NewGRFs are present, we are very strict in MP mode */
    let gcf_res = is_good_grf_config_list(grfconfig());
    log_grf_changes();

    if a.networking() && gcf_res != GRFListCompatibility::GLC_ALL_GOOD {
        return Err(Failure::ReturnFalse(
            STR_NETWORK_ERROR_CLIENT_NEWGRF_MISMATCH,
        ));
    }

    match gcf_res {
        GRFListCompatibility::GLC_COMPATIBLE => {
            show_critical(STR_NEWGRF_COMPATIBLE_LOAD_WARNING);
        }
        GRFListCompatibility::GLC_NOT_FOUND => {
            show_critical(STR_NEWGRF_DISABLED_WARNING);
            set_pause_mode(PauseModes::from_element(PauseMode::Error));
        }
        _ => {}
    }

    /* The value of TimerGameCalendar::date_fract got divided, so make sure that old games are converted correctly. */
    if version_before_minor(SaveLoadVersion::SLV_11, 1)
        || (version_before(SaveLoadVersion::SLV_147)
            && i32::from(calendar_date_fract()) > DAY_TICKS)
    {
        set_calendar_date_fract(calendar_date_fract() / 885);
    }

    /* Update current year
     * must be done before loading sprites as some newgrfs check it */
    timer_game_calendar::set_date(calendar_date(), calendar_date_fract());

    /* Only new games can use wallclock units. */
    if version_before(SaveLoadVersion::SLV_ECONOMY_MODE_TIMEKEEPING_UNITS) {
        settings
            .economy
            .timekeeping_units
            .set(TimekeepingUnits::TKU_CALENDAR);
    }

    /* Set the correct default for 'minutes per year' if the savegame was created before the setting existed. */
    if version_before(SaveLoadVersion::SLV_CALENDAR_SUB_DATE_FRACT) {
        settings
            .economy
            .minutes_per_calendar_year
            .set(DEF_MINUTES_PER_YEAR);
    }

    /* Update economy year. If we don't have a separate economy date saved, follow the calendar date. */
    if version_before(SaveLoadVersion::SLV_ECONOMY_DATE) {
        timer_game_economy::set_date(
            EconomyDate::from_base(calendar_date().base()),
            calendar_date_fract(),
        );
    } else {
        timer_game_economy::set_date(economy_date(), economy_date_fract());
    }

    /*
     * Force the old behaviour for compatibility reasons with old savegames. As new
     * settings can only be loaded from new savegames loading old savegames with new
     * versions of OpenTTD will normally initialize settings newer than the savegame
     * version with "new game" defaults which the player can define to their liking.
     * For some settings we override that to keep the behaviour the same as when the
     * game was saved.
     *
     * Note that there is no non-stop in here. This is because the setting could have
     * either value in TTDPatch. To convert it properly the user has to make sure the
     * right value has been chosen in the settings. Otherwise we will be converting
     * it incorrectly in half of the times without a means to correct that.
     */
    force_old_behaviour(settings);

    /* Load the sprites */
    let world = a.world();
    crate::gfxinit::gfx_load_sprites();
    load_string_width_table(FontSizes::REQUIRED);

    /* Copy temporary data to Engine pool */
    crate::saveload::engine_sl::copy_temp_engine_data(a.capabilities());

    /* Connect front and rear engines of multiheaded trains and converts
     * subtype to the new format */
    if version_before_minor(SaveLoadVersion::SLV_17, 1) {
        vehicle_sl::convert_old_multihead_to_new(vs)?;
    }

    /* Connect front and rear engines of multiheaded trains */
    vehicle_sl::connect_multiheaded_trains(vs);

    /* Fix the CargoPackets *and* fix the caches of CargoLists.
     * If this isn't done before Stations and especially Vehicles are
     * running their AfterLoad we might get in trouble. In the case of
     * vehicles we could give the wrong (cached) count of items in a
     * vehicle which causes different results when getting their caches
     * filled; and that could eventually lead to desyncs. */
    crate::saveload::cargopacket_sl::after_load(s);

    /* Update all vehicles: Phase 1 */
    vehicle_sl::after_load_vehicles_phase1(vs, true)?;

    /* Old orders are no longer needed. */
    crate::saveload::order_sl::clear_old_orders();

    /* make sure there is a town in the game */
    if session::game_mode() == GameMode::GM_NORMAL && TOWN_POOL.num_items() == 0 {
        return Err(Failure::ReturnFalse(STR_ERROR_NO_TOWN_IN_SCENARIO));
    }

    /* The void tiles on the southern border used to belong to a wrong class (pre 4.3).
     * This problem appears in savegame version 21 too, see r3455. But after loading the
     * savegame and saving again, the buggy map array could be converted to new savegame
     * version. It didn't show up before r12070. */
    if version_before(SaveLoadVersion::SLV_87) {
        super::update_void_tiles(s);
    }

    /* Fix the cache for cargo payments. */
    super::fix_cargo_payments();

    if version_before(SaveLoadVersion::SLV_WATER_TILE_TYPE) {
        /* Prior to SLV_WATER_TILE_TYPE, the water tile type was stored differently from the enumeration. This has to be
         * converted before SLV_72 and SLV_82 conversions which use GetWaterTileType. */
        super::water_tile_type(s);
    }

    if version_before(SaveLoadVersion::SLV_72) && !super::station_types(s) {
        return Err(Failure::ReturnFalse(STR_NULL));
    }

    if version_before(SaveLoadVersion::SLV_INCREASE_STATION_TYPE_FIELD_SIZE) {
        /* Expansion of station type field in m6 */
        super::station_type_field_size(s);
    }

    /* Check the station tiles' owners and set up the station spread, the road stops and the oil rigs. */
    super::station_tiles(s)?;

    /* In version 6.1 we put the town index in the map-array. To do this, we need
     *  to use m2 (16bit big), so we need to clean m2, and that is where this is
     *  all about ;) */
    if version_before_minor(SaveLoadVersion::SLV_6, 1) {
        super::town_indices(s);
    }

    /* Force the freeform edges to false for old savegames. */
    if version_before(SaveLoadVersion::SLV_111) {
        settings.construction.freeform_edges.set(false);
    }

    /* From version 9.0, we update the max passengers of a town (was sometimes negative
     *  before that. */
    if version_before(SaveLoadVersion::SLV_9) {
        super::town_max_pass();
    }

    /* From version 16.0, we included autorenew on engines, which are now saved, but
     *  of course, we do need to initialize them for older savegames. */
    if version_before(SaveLoadVersion::SLV_16) {
        let client_settings = (!a.network_dedicated()).then(|| settings_client().company.get());
        companies::company_renewal(s, client_settings);
    }

    if version_before(SaveLoadVersion::SLV_48) {
        super::rail_ground_bits(s);
    }

    if version_before(SaveLoadVersion::SLV_61) {
        /* Added the RoadType */
        let old_bridge = version_before(SaveLoadVersion::SLV_42);
        super::road_type_bits(s, old_bridge)?;
    }

    if version_before(SaveLoadVersion::SLV_114) {
        let fix_roadtypes = !version_before(SaveLoadVersion::SLV_61);
        let old_bridge = version_before(SaveLoadVersion::SLV_42);
        super::road_owners(s, fix_roadtypes, old_bridge)?;
    }

    /* Railtype moved from m3 to m8 in version SLV_EXTEND_RAILTYPES. */
    if version_before(SaveLoadVersion::SLV_EXTEND_RAILTYPES) {
        super::rail_type_to_m8(s);
    }

    if version_before(SaveLoadVersion::SLV_42) {
        convert_bridges(s);

        vehicles::vehicles_on_bridges(s)?;
    }

    if version_before(SaveLoadVersion::SLV_ROAD_TYPES) {
        /* Add road subtypes */
        super::road_subtypes(s);
    }

    /* Elrails got added in rev 24 */
    if version_before(SaveLoadVersion::SLV_24) {
        let min_rail = vehicles::rail_types(vs);

        /* .. so we convert the entire map from normal to elrail (so maintain "fairness") */
        convert_map_rail_types(s, min_rail);
    }

    /* In version 16.1 of the savegame a company can decide if trains, which get
     * replaced, shall keep their old length. In all prior versions, just default
     * to false */
    if version_before_minor(SaveLoadVersion::SLV_16, 1) {
        companies::company_renew_keep_length(s);
    }

    if version_before(SaveLoadVersion::SLV_123) {
        /* Waypoints became subclasses of stations ... */
        crate::saveload::waypoint_sl::move_waypoints_to_base_stations(s, orders)?;
        /* ... and buoys were moved to waypoints. */
        move_buoys_to_waypoints(orders);
    }

    /* From version 15, we moved a semaphore bit from bit 2 to bit 3 in m4, making
     *  room for PBS. Now in version 21 move it back :P. */
    if version_before(SaveLoadVersion::SLV_21) && !version_before(SaveLoadVersion::SLV_15) {
        super::semaphore_bit(s);
    }

    if version_before(SaveLoadVersion::SLV_25) {
        vehicles::wait_for_slot(s);
    }

    if version_before(SaveLoadVersion::SLV_26) {
        super::station_last_vehicle_type(s);
    }

    crate::rail_yapf::yapf_notify_track_layout_change(
        TileIndex::INVALID_TILE,
        Track::INVALID_TRACK,
    );

    if version_before(SaveLoadVersion::SLV_34) {
        companies::company_livery_resets(s);
    }

    companies::company_available_types(s);

    after_load_stations(s);

    /* Time starts at 0 instead of 1920.
     * Account for this in older games by adding an offset */
    if version_before(SaveLoadVersion::SLV_31) {
        set_calendar_date(calendar_date() + CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR);
        set_calendar_year(calendar_year() + CalendarTime::ORIGINAL_BASE_YEAR);
        set_economy_date(economy_date() + EconomyTime::DAYS_TILL_ORIGINAL_BASE_YEAR);
        set_economy_year(economy_year() + EconomyTime::ORIGINAL_BASE_YEAR);

        super::station_build_dates(s);
        super::engine_intro_dates(a.capabilities());
        companies::company_inaugurated_years(s);
        super::industry_prod_years();

        vehicles::vehicle_years(s);
    }

    /* From 32 on we save the industry who made the farmland.
     *  To give this prettiness to old savegames, we remove all farmfields and
     *  plant new ones. */
    if version_before(SaveLoadVersion::SLV_32) {
        // SAFETY: The module's contract: the process-lifetime industry table.
        super::farm_fields(unsafe { &*world.industry });
    }

    /* Setting no refit flags to all orders in savegames from before refit in orders were added */
    if version_before(SaveLoadVersion::SLV_36) {
        vehicles::no_refit(orders);
    }

    /* from version 38 we have optional elrails, since we cannot know the
     * preference of a user, let elrails enabled; it can be disabled manually */
    if version_before(SaveLoadVersion::SLV_38) {
        settings.vehicle.disable_elrails.set(false);
    }
    /* do the same as when elrails were enabled/disabled manually just now */
    crate::elrail::update_disable_elrail_setting_state(
        session,
        vs.scheduler(),
        settings.vehicle.disable_elrails.get(),
        false,
    );
    (session.rail_gui)();

    /* From version 53, the map array was changed for house tiles to allow
     * space for newhouses grf features. A new byte, m7, was also added. */
    if version_before(SaveLoadVersion::SLV_53) {
        super::house_construction_bits(s);
    }

    if version_before(SaveLoadVersion::SLV_INCREASE_HOUSE_LIMIT) {
        /* House type is moved from m4 + m3[6] to m8. */
        super::house_type_to_m8(s);
    }

    if version_before(SaveLoadVersion::SLV_PROTECT_PLACED_HOUSES) {
        super::house_protection(s);
    }

    /* Check and update house and town values */
    crate::town::house::update_houses_and_towns(a.town(), s);

    if version_before(SaveLoadVersion::SLV_43) {
        super::industry_animation_state(s);
    }

    if version_before(SaveLoadVersion::SLV_45) {
        vehicles::paid_for_flag(s);
    }

    /* Buoys do now store the owner of the previous water tile, which can never
     * be OWNER_NONE. So replace OWNER_NONE with OWNER_WATER. */
    if version_before(SaveLoadVersion::SLV_46) {
        super::buoy_tile_owners(s);
    }

    if version_before(SaveLoadVersion::SLV_50) {
        vehicles::aircraft_speed(vs);
    }

    super::company_faces(s);

    if version_before(SaveLoadVersion::SLV_52) {
        super::statue_towns(s);
    }

    /* A setting containing the proportion of towns that grow twice as
     * fast was added in version 54. From version 56 this is now saved in the
     * town as cities can be built specifically in the scenario editor. */
    if version_before(SaveLoadVersion::SLV_56) {
        super::larger_towns();
    }

    if version_before(SaveLoadVersion::SLV_57) {
        /* Added a FIFO queue of vehicles loading at stations */
        super::fill_loading_queues(s);
    } else if version_before(SaveLoadVersion::SLV_59) {
        /* For some reason non-loading vehicles could be in the station's loading vehicle list */
        super::clean_loading_queues(s);
    }

    if version_before(SaveLoadVersion::SLV_58) {
        /* Setting difficulty industry_density other than zero get bumped to +1
         * since a new option (very low at position 1) has been added */
        bump_industry_density(settings);

        /* Same goes for number of towns, although no test is needed, just an increment */
        settings
            .difficulty
            .number_towns
            .set(settings.difficulty.number_towns.get().wrapping_add(1));
    }

    if version_before(SaveLoadVersion::SLV_64) {
        /* Since now we allow different signal types and variants on a single tile.
         * Move signal states to m4 to make room and clone the signal type/variant. */
        super::signal_states(s);
    }

    if version_before(SaveLoadVersion::SLV_69) {
        vehicles::drive_through_state(s);
    }

    if version_before(SaveLoadVersion::SLV_70) {
        /* Added variables to support newindustries */
        super::industry_founders();
    }

    /* From version 82, old style canals (above sealevel (0), WATER owner) are no longer supported.
     * Replace the owner for those by OWNER_NONE. */
    if version_before(SaveLoadVersion::SLV_82) {
        super::canal_owner(s);
    }

    /*
     * Add the 'previous' owner to the ship depots so we can reset it with
     * the correct values when it gets destroyed. This prevents that
     * someone can remove canals owned by somebody else and it prevents
     * making floods using the removal of ship depots.
     */
    if version_before(SaveLoadVersion::SLV_83) {
        super::ship_depot_owner(s);
    }

    if version_before(SaveLoadVersion::SLV_74) {
        super::goods_ratings(s);
    }

    if version_before(SaveLoadVersion::SLV_78) {
        /* At version 78, industry cargo types can be changed, and are stored with the industry. For older save versions
         * copy the IndustrySpec's cargo types over to the Industry. */
        super::industry_cargo_types();
    }

    /* Industry cargo slots were fixed size before (and including) SLV_VEHICLE_ECONOMY_AGE (either 2/3 or 16/16),
     * after this they are dynamic. Trim excess slots. */
    if version_before_or_at(SaveLoadVersion::SLV_VEHICLE_ECONOMY_AGE) {
        super::industry_cargo_slots();
    }

    /* Before version 81, the density of grass was always stored as zero, and
     * grassy trees were always drawn fully grassy. Furthermore, trees on rough
     * land used to have zero density, now they have full density. Therefore,
     * make all grassy/rough land trees have a density of 3. */
    if version_before(SaveLoadVersion::SLV_81) {
        super::tree_density(s);
    }

    if version_before(SaveLoadVersion::SLV_93) {
        // SAFETY: The module's contract: the process-lifetime global.
        vehicles::convert_orders(orders, unsafe { a.savegame_type.read() });
    } else if version_before(SaveLoadVersion::SLV_94) {
        /* Unload and transfer are now mutual exclusive. */
        vehicles::unload_transfer(orders);
    } else if version_before(SaveLoadVersion::SLV_DEPOT_UNBUNCHING) {
        /* OrderDepotActionFlags were moved, instead of starting at bit 4 they now start at bit 3. */
        vehicles::depot_action_bits(orders);
    }

    /* The water class was moved/unified. */
    if version_before(SaveLoadVersion::SLV_146) {
        super::water_class(s);
    }

    if version_before(SaveLoadVersion::SLV_86) {
        super::canal_water_class(s)?;
    }

    if version_before(SaveLoadVersion::SLV_87) {
        companies::dead_company_tiles(frame.ownership);
    }

    if version_before(SaveLoadVersion::SLV_88) {
        /* Profits are now with 8 bit fract */
        vehicles::profit_fract(s);
    }

    if version_before(SaveLoadVersion::SLV_91) {
        /* Increase HouseAnimationFrame from 5 to 7 bits */
        super::house_animation_frame(s);
    }

    if version_before(SaveLoadVersion::SLV_62) {
        crate::fleet::update_after_load(company.identity.groups); // Ensure statistics pool is initialised before trying to delete vehicles

        /* Remove all trams from savegames without tram support.
         * There would be trams without tram track under causing crashes sooner or later. */
        vehicles::delete_trams(vs);
    }

    if version_before(SaveLoadVersion::SLV_99) {
        /* Set newly introduced WaterClass of industry tiles, and replace "house construction year" with "house age" */
        super::industry_water_class_and_house_age(s)?;
    }

    /* Move the signal variant back up one bit for PBS. We don't convert the old PBS
     * format here, as an old layout wouldn't work properly anyway. To be safe, we
     * clear any possible PBS reservations as well. */
    if version_before(SaveLoadVersion::SLV_100) {
        super::pbs_signal_variant(s);
    }

    /* Reserve all tracks trains are currently on. */
    if version_before(SaveLoadVersion::SLV_101) {
        vehicles::reserve_train_tracks(vs);
    }

    if version_before(SaveLoadVersion::SLV_103) {
        /* Non-town-owned roads now store the closest town */
        // SAFETY: The module's contract: the process-lifetime road command table.
        crate::road_cmd::update_nearest_town_for_road_tiles(unsafe { &*a.road }, false);

        /* signs with invalid owner left from older savegames */
        super::sign_owners(s);

        /* Station can get named based on an industry type, but the current ones
         * are not, so mark them as if they are not named by an industry. */
        super::station_industry_names(s);
    }

    if version_before(SaveLoadVersion::SLV_104) {
        vehicles::aircraft_part_engines(s);

        /* More companies ... */
        companies::company_bankrupt_asked(s);

        super::engine_company_avail(a.capabilities());

        super::town_ratings();
    }

    if version_before(SaveLoadVersion::SLV_112) {
        /* Check for HQ bit being set, instead of using map accessor,
         * since we've already changed it code-wise */
        super::hq_bits(s);
    }
    if version_before(SaveLoadVersion::SLV_144) {
        super::object_bits(s);
    }

    if version_before(SaveLoadVersion::SLV_147) && !super::make_objects(s, &OBJECT_POOL) {
        return Err(Failure::Error(STR_ERROR_TOO_MANY_OBJECTS));
    }

    if version_before(SaveLoadVersion::SLV_113) {
        split_town_layout(settings);

        /* Initialize layout of all towns. Older versions were using different
         * generator for random town layout, use it if needed. */
        super::town_layouts(s);
    }

    if version_before(SaveLoadVersion::SLV_114) {
        /* There could be (deleted) stations with invalid owner, set owner to OWNER NONE. */
        super::station_owners(s);
    }

    /* Trains could now stop in a specific location. */
    if version_before(SaveLoadVersion::SLV_117) {
        super::station_order_stop_location(orders);
    }

    if version_before(SaveLoadVersion::SLV_120) {
        companies::company_vehicle_defaults(s, old_vds().get());
    }

    if version_before(SaveLoadVersion::SLV_121) {
        /* Delete small ufos heading for non-existing vehicles */
        vehicles::delete_ufos(vs);

        /* We didn't store cargo payment yet, so make them for vehicles that are
         * currently at a station and loading/unloading. If they don't get any
         * payment anymore they just removed in the next load/unload cycle.
         * However, some 0.7 versions might have cargo payment. For those we just
         * add cargopayment for the vehicles that don't have it.
         */
        super::make_cargo_payments(s);
    }

    if version_before(SaveLoadVersion::SLV_122) {
        crate::animated_tile::afterload_remove_invalid();
    }

    if version_before(SaveLoadVersion::SLV_NONFLOODING_WATER_TILES) {
        super::non_flooding_water(s);
    }

    if version_before(SaveLoadVersion::SLV_ANIMATED_TILE_STATE_IN_MAP) {
        crate::animated_tile::afterload_set_state();
    }

    if version_before(SaveLoadVersion::SLV_124) && !version_before(SaveLoadVersion::SLV_1) {
        /* The train station tile area was added, but for really old (TTDPatch) it's already valid. */
        super::waypoint_areas(s);
    }

    if version_before(SaveLoadVersion::SLV_125) {
        /* Convert old subsidies */
        super::subsidies(s);
    }

    if version_before(SaveLoadVersion::SLV_126) {
        recompute_inflation(settings);
    }

    if version_before(SaveLoadVersion::SLV_128) {
        super::depot_indices(orders);
    }

    /* The behaviour of force_proceed has been changed. Now
     * it counts signals instead of some random time out. */
    if version_before(SaveLoadVersion::SLV_131) {
        vehicles::force_proceed(s);
    }

    /* The bits for the tree ground and tree density have
     * been swapped (m2 bits 7..6 and 5..4. */
    if version_before(SaveLoadVersion::SLV_135) {
        super::snow_and_tree_bits(s);
    }

    /* Wait counter and load/unload ticks got split. */
    if version_before(SaveLoadVersion::SLV_136) {
        vehicles::wait_counters(s);
    }

    /* Airport tile animation uses animation frame instead of other graphics id */
    if version_before(SaveLoadVersion::SLV_137) {
        super::airport_animation_frame(s);
    }

    /* Oilrig was moved from id 15 to 9. */
    if version_before(SaveLoadVersion::SLV_139) {
        super::oil_rig_type(s);
    }

    if version_before(SaveLoadVersion::SLV_140) {
        super::airport_sizes(s);
    }

    if version_before(SaveLoadVersion::SLV_141) {
        reset_void_tropic_zones(s);

        /* We need to properly number/name the depots.
         * The first step is making sure none of the depots uses the
         * 'default' names, after that we can assign the names. */
        super::depot_names(s);
    }

    if version_before(SaveLoadVersion::SLV_142) {
        super::depot_build_dates();
    }

    if version_before(SaveLoadVersion::SLV_145) {
        super::airport_rotation(s);
    }

    /* In old versions it was possible to remove an airport while a plane was
     * taking off or landing. This gives all kind of problems when building
     * another airport in the same station so we don't allow that anymore.
     * For old savegames with such aircraft we just throw them in the air and
     * treat the aircraft like they were flying already. */
    if version_before(SaveLoadVersion::SLV_146) {
        vehicles::aircraft_without_airport(vs);
    }

    /* Move the animation frame to the same location (m7) for all objects. */
    if version_before(SaveLoadVersion::SLV_147) {
        super::animation_frame_to_m7(s);
    }

    /* Add (random) colour to all objects. */
    if version_before(SaveLoadVersion::SLV_148) {
        super::object_colours(s, &OBJECT_POOL);
    }

    if version_before(SaveLoadVersion::SLV_149) {
        clear_station_water_classes(s);

        /* Waypoints with custom name may have a non-unique town_cn,
         * renumber those. First set all affected waypoints to the
         * highest possible number to get them numbered in the
         * order they have in the pool. */
        super::waypoint_names(s);
    }

    if version_before(SaveLoadVersion::SLV_152) {
        crate::industry::industry_build_data_reset(); // Initialize industry build data.

        /* The moment vehicles go from hidden to visible changed. This means
         * that vehicles don't always get visible anymore causing things to
         * get messed up just after loading the savegame. This fixes that. */
        vehicles::vehicles_in_tunnels(s);
    }

    if version_before(SaveLoadVersion::SLV_153) {
        vehicles::road_stop_entered(s);
    }

    if version_before(SaveLoadVersion::SLV_156) {
        /* The train's pathfinder lost flag got moved. */
        vehicles::pathfinder_lost_flag(s);

        /* Introduced terraform/clear limits. */
        companies::company_landscaping_limits(s);
    }

    if version_before(SaveLoadVersion::SLV_CONSISTENT_PARTIAL_Z) {
        /*
         * The logic of GetPartialPixelZ has been changed, so the resulting Zs on
         * the map are consistent. This requires that the Z position of some
         * vehicles is updated to reflect this new situation.
         *
         * This needs to be before SLV_158, because that performs asserts using
         * GetSlopePixelZ which internally uses GetPartialPixelZ.
         */
        vehicles::consistent_partial_z(s);
    }

    if version_before(SaveLoadVersion::SLV_158) {
        vehicles::vehicle_inclination(vs);
    }

    if version_before(SaveLoadVersion::SLV_159) {
        convert_reverse_at_signals(settings);

        settings
            .vehicle
            .max_train_length
            .set(vehicles::max_train_length(
                s,
                settings.vehicle.max_train_length.get(),
            ));
    }

    if version_before(SaveLoadVersion::SLV_160) {
        /* Setting difficulty industry_density other than zero get bumped to +1
         * since a new option (minimal at position 1) has been added */
        bump_industry_density(settings);
    }

    if version_before(SaveLoadVersion::SLV_161) {
        /* Before savegame version 161, persistent storages were not stored in a pool. */

        if !version_before(SaveLoadVersion::SLV_76) {
            super::industry_storages();
        }

        if !version_before(SaveLoadVersion::SLV_145) {
            super::airport_storages(s);
        }
    }

    convert_snow_line_height(settings);

    if version_before(SaveLoadVersion::SLV_164) && !version_before(SaveLoadVersion::SLV_32) {
        /* We store 4 fences in the field tiles instead of only SE and SW. */
        super::field_fences(s);
    }

    if version_before(SaveLoadVersion::SLV_165) {
        super::town_goals();
    }

    if version_before(SaveLoadVersion::SLV_165) {
        convert_saved_scrollpos();
    }

    /* When any NewGRF has been changed the availability of some vehicles might
     * have been changed too. e->company_avail must be set to 0 in that case
     * which is done by StartupEngines(). */
    if gcf_res != GRFListCompatibility::GLC_ALL_GOOD {
        a.startup_engines();
    }

    /* The road owner of standard road stops was not properly accounted for. */
    if version_before(SaveLoadVersion::SLV_172) {
        super::road_stop_owner(s);
    }

    if version_before(SaveLoadVersion::SLV_175) {
        /* Introduced tree planting limit. */
        companies::company_tree_limits(s);
    }

    if version_before(SaveLoadVersion::SLV_177) {
        clamp_inflation();

        /* We have to convert the quarters of bankruptcy into months of bankruptcy */
        companies::company_months_of_bankruptcy(s);
    }

    if version_before(SaveLoadVersion::SLV_182) {
        /* Aircraft acceleration variable was bonkers */
        vehicles::aircraft_acceleration(vs);

        /* Blocked tiles could be reserved due to a bug, which causes
         * other places to assert upon e.g. station reconstruction. */
        super::blocked_station_reservations(s);
    }

    convert_units(settings, old_units().get());

    if version_before(SaveLoadVersion::SLV_186) {
        /* Move ObjectType from map to pool */
        super::object_types_to_pool(s, &OBJECT_POOL);
    }

    /* Beyond this point, tile types which can be accessed by vehicles must be in a valid state. */

    /* Update all vehicles: Phase 2 */
    vehicle_sl::after_load_vehicles_phase2(vs, true)?;

    /* The center of train vehicles was changed, fix up spacing. */
    if version_before(SaveLoadVersion::SLV_164) {
        vehicle_sl::fixup_train_lengths(vs);
    }

    /* In version 2.2 of the savegame, we have new airports, so status of all aircraft is reset.
     * This has to be called after all map array updates */
    if version_before_minor(SaveLoadVersion::SLV_2, 2) {
        vehicle_sl::update_old_aircraft(vs);
    }

    if version_before(SaveLoadVersion::SLV_188) {
        /* Fix articulated road vehicles.
         * Some curves were shorter than other curves.
         * Now they have the same length, but that means that trailing articulated parts will
         * take longer to go through the curve than the parts in front which already left the curve.
         * So, make articulated parts catch up. */
        vehicles::articulated_curves(vs, frame.road);
    }

    if version_before(SaveLoadVersion::SLV_190) {
        super::order_timetabled_flags(orders);
    }

    /*
     * Only keep order-backups for network clients (and when replaying).
     * If we are a network server or not networking, then we just loaded a previously
     * saved-by-server savegame. There are no clients with a backup, so clear it.
     * Furthermore before savegame version SLV_192 the actual content was always corrupt.
     */
    if (session.scripts_enabled)() {
        // `#ifndef DEBUG_DUMP_COMMANDS`; the callee tests `_networking` and `SLV_192`.
        super::clear_order_backups(orders);
    }

    if version_before(SaveLoadVersion::SLV_198) {
        /* Convert towns growth_rate and grow_counter to ticks */
        super::town_growth_ticks();
    }

    if version_before(SaveLoadVersion::SLV_EXTEND_INDUSTRY_CARGO_SLOTS) {
        /* Make sure added industry cargo slots are cleared */
        super::industry_last_accepted();
    }

    if version_before(SaveLoadVersion::SLV_SHIPS_STOP_IN_LOCKS) {
        /* Move ships from lock slope to upper or lower position. */
        vehicles::ships_in_locks(s);
    }

    if version_before(SaveLoadVersion::SLV_TOWN_CARGOGEN) {
        /* Ensure the original cargo generation mode is used */
        settings
            .economy
            .town_cargogen_mode
            .set(TownCargoGenMode::TCGM_ORIGINAL);
    }

    if version_before(SaveLoadVersion::SLV_SERVE_NEUTRAL_INDUSTRIES) {
        /* Ensure the original neutral industry/station behaviour is used */
        settings.station.serve_neutral_industries.set(true);

        /* Link oil rigs to their industry and back. */
        super::oil_rig_links(s);
    } else {
        /* Link neutral station back to industry, as this is not saved. */
        super::neutral_station_industries();
    }

    if version_before(SaveLoadVersion::SLV_TREES_WATER_CLASS) {
        /* Update water class for trees. */
        super::tree_water_class(s);
    }

    /* Update structures for multitile docks */
    if version_before(SaveLoadVersion::SLV_MULTITILE_DOCKS) {
        super::multitile_docks(s);
    }

    if version_before(SaveLoadVersion::SLV_REPAIR_OBJECT_DOCKING_TILES) {
        /* Placing objects on docking tiles was not updating adjacent station's docking tiles. */
        super::station_docking_tiles(s);
    }

    /* Make sure all industries exclusive supplier/consumer set correctly. */
    if version_before(SaveLoadVersion::SLV_GS_INDUSTRY_CONTROL) {
        super::industry_exclusivity();
    }

    if version_before(SaveLoadVersion::SLV_GROUP_REPLACE_WAGON_REMOVAL) {
        /* Propagate wagon removal flag for compatibility */
        super::group_replace_flags(s);
    }

    /* Use current order time to approximate last loading time */
    if version_before(SaveLoadVersion::SLV_LAST_LOADING_TICK) {
        vehicles::last_loading_tick(s);
    }

    /* Road stops is 'only' updating some caches, but they are needed for PF calls in SLV_MULTITRACK_LEVEL_CROSSINGS teleporting. */
    crate::road_stop::after_load_road_stops(s);

    /* Road vehicles stopped on multitrack level crossings need teleporting to a depot
     * to avoid crashing into the side of the train they're waiting for. */
    if version_before(SaveLoadVersion::SLV_MULTITRACK_LEVEL_CROSSINGS) {
        /* Teleport road vehicles to the nearest depot. */
        vehicles::teleport_road_vehicles(vs);

        if version_before_or_at(SaveLoadVersion::SLV_MULTITRACK_LEVEL_CROSSINGS) {
            reset_tree_counters(s);
        }

        refresh_level_crossings(a);
    }

    /* Compute station catchment areas. This is needed here in case UpdateStationAcceptance is called below. */
    crate::station::recompute_catchment_for_all(&crate::station::Ctx::from_shared(s));

    /* Station acceptance is some kind of cache */
    if version_before(SaveLoadVersion::SLV_127) {
        super::station_acceptance(s);
    }

    if version_before(SaveLoadVersion::SLV_SAVEGAME_ID) {
        (session.generate_id)();
    }

    if version_before(SaveLoadVersion::SLV_AI_START_DATE) {
        deduce_competitor_timeout();
    }

    if version_before(SaveLoadVersion::SLV_NEWGRF_LAST_SERVICE) {
        /* Set service date provided to NewGRF. */
        vehicles::newgrf_last_service(s);
    }

    if version_before(SaveLoadVersion::SLV_SHIP_ACCELERATION) {
        /* NewGRF acceleration information was added to ships. */
        vehicles::ship_acceleration(vs);
    }

    if version_before(SaveLoadVersion::SLV_MAX_LOAN_FOR_COMPANY) {
        companies::company_max_loans(s);
    }

    if version_before(SaveLoadVersion::SLV_SCRIPT_RANDOMIZER) {
        crate::script_object::initialize_randomizers();
    }

    if version_before(SaveLoadVersion::SLV_COMPANY_INAUGURATED_PERIOD_V2) {
        companies::company_calendar_years(s);
    }

    if !version_before(SaveLoadVersion::SLV_INCREASE_HOUSE_LIMIT)
        && version_before_or_at(SaveLoadVersion::SLV_SCRIPT_SAVE_INSTANCES)
    {
        super::engine_flags(a.capabilities());
    }

    companies::company_liveries(s);

    super::group_numbers(s);

    /* Perform rail type and road type conversion if necessary (AfterLoadLabelMaps). */
    crate::type_registry::after_load_label_maps(s, World::new(s).types.count());
    crate::saveload::company_sl::after_load_company_stats(s);
    super::after_load_story_book();

    gamelog::print_debug(1);

    initialize_windows_and_caches(a);
    /* Restore the signals */
    (a.reset_signal_handlers)();

    // SAFETY: The module's contract: the process-lifetime station table.
    crate::saveload::linkgraph_sl::after_load_link_graphs(session.schedule(), company, unsafe {
        &*session.station
    });

    vehicles::check_ground_vehicle_z(s);

    /* Start the scripts. This MUST happen after everything else except
     * starting a new company. */
    start_scripts(a, frame.unwind)?;

    /* If Load Scenario / New (Scenario) Game is used,
     *  a company does not exist yet. So create one here.
     * 1 exception: network-games. Those can have 0 companies
     *   But this exception is not true for non-dedicated network servers! */
    if !a.networking() || (a.networking() && a.network_server() && !a.network_dedicated()) {
        let first_human_company = crate::company::get_first_playable_company_id(company);
        if !is_valid_id(company, first_human_company) {
            let c = crate::company::do_startup_new_company(
                company,
                frame.unwind,
                false,
                first_human_company,
            )?;
            CompanyRef(c).set_settings(settings_client().company.get());
        }
    }

    Ok(())
}

/// [`after_load_game`] for `AfterLoadGame`, which has installed the signal handlers and raises
/// the failure the result names.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_after_load_game(
    a: &Services,
    ownership: &crate::tile_owner::Context,
    road: *mut CommandSlot,
    unwind: *mut ScriptUnwind,
) -> AfterLoadResult {
    after_load_game(
        a,
        &Frame {
            ownership,
            road,
            unwind,
        },
    )
    .into()
}

/// `ReloadNewGRFData`: reload all `NewGRF` files during a running game. This is a cut-down
/// version of [`after_load_game`]. `Err` is the message of the `SlErrorCorrupt` it reached.
///
/// XXX - We need to reset the vehicle position hash because with a non-empty hash
/// `AfterLoadVehicles()` will loop infinitely. We need `AfterLoadVehicles()` to recalculate
/// vehicle data as some `NewGRF` vehicle sets could have been removed or added and changed
/// statistics.
pub(crate) fn reload_newgrf_data(a: &Services) -> Result<(), &'static CStr> {
    let s = a.shared();
    let company = a.session().company();
    let vs = a.vehicles();
    /* reload grf data */
    crate::gfxinit::gfx_load_sprites();
    load_string_width_table(FontSizes::REQUIRED);
    recompute_prices();
    /* reload vehicles */
    a.reset_vehicle_hash();
    /* Perform rail type and road type conversion if necessary (AfterLoadLabelMaps). */
    crate::type_registry::after_load_label_maps(s, World::new(s).types.count());
    vehicle_sl::after_load_vehicles_phase1(vs, false)?;
    vehicle_sl::after_load_vehicles_phase2(vs, false)?;
    a.startup_engines();
    crate::fleet::update_after_load(company.identity.groups);
    /* update station graphics */
    after_load_stations(s);
    /* Update company statistics. */
    crate::saveload::company_sl::after_load_company_stats(s);
    /* Check and update house and town values */
    crate::town::house::update_houses_and_towns(a.town(), s);
    /* Delete news referring to no longer existing entities */
    (a.delete_invalid_engine_news)();
    /* Update livery selection windows */
    let mut i = CompanyID::Begin;
    while i < MAX_COMPANIES {
        invalidate_window_data(
            WindowClass::WC_COMPANY_COLOUR,
            WindowNumber::from_base(i32::from(i.base())),
            0,
            false,
        );
        i.increment();
    }
    /* Update company infrastructure counts. */
    invalidate_window_classes_data(WindowClass::WC_COMPANY_INFRASTRUCTURE, 0, false);
    invalidate_window_classes_data(WindowClass::WC_BUILD_TOOLBAR, 0, false);
    (a.invalidate_all_picker_windows)();
    /* redraw the whole screen */
    mark_whole_screen_dirty();
    crate::train::check_trains_lengths(vs);
    Ok(())
}

/// [`reload_newgrf_data`] for `ReloadNewGRFData`: the message its C++ caller raises, or null.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_reload_newgrf_data(a: &Services) -> *const c_char {
    reload_newgrf_data(a).map_or_else(CStr::as_ptr, |()| std::ptr::null())
}

#[cfg(test)]
mod tests;
