/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The tables of `src/table/settings/*.ini`, which the build script (`build/settingsgen.rs`)
//! turns into statics, and what the rows are made of.
//!
//! The rows keep the names of the original's constants. Each is an `i64` here, in which every
//! expression of the files has the value the original's integer types give it, before it becomes
//! the descriptor's `int32_t` or `uint32_t`.

use super::strings;
use crate::base_media_music::BASE_MUSIC_INI_SET;
use crate::base_media_sounds::BASE_SOUNDS_INI_SET;
use crate::company_func::COMPANY_MANAGER_FACE;
use crate::currency::{Currencies, CurrencySpec};
use crate::debug::debug_reconsider_send_remote_messages;
use crate::driver::{
    CUR_RESOLUTION, INI_BLITTER, INI_MUSICDRIVER, INI_SOUNDDRIVER, INI_VIDEODRIVER,
    RIGHTCLICK_EMULATE,
};
use crate::economy_type::{self, EconomyType, MAX_LOAN_LIMIT};
#[cfg(any(feature = "freetype", windows, test))]
use crate::fontcache::{FCSETTINGS, FontCacheSettings};
use crate::game_state::GameState;
use crate::genworld::{self, TgenSmoothness};
use crate::gfx_func::screen::{FULLSCREEN, GUI_SCALE_CFG, SUPPORT8BPP, mark_whole_screen_dirty};
use crate::gfx_type::Colours;
use crate::industrytype::NativeVec;
use crate::linkgraph_type::DistributionType;
use crate::network_client::{network_update_client_name, network_validate_client_name};
use crate::network_lifecycle::{network_update_server_game_type, network_validate_server_name};
use crate::network_server::change_network_restart_time;
use crate::openttd::{DisplayOptions, GameMode};
use crate::rail_gui::SignalCycleSettings;
use crate::saveload::descriptor::{SaveLoad, member_address, setting_save, var_size};
use crate::saveload::settings_sl::OLD_DIFF_CUSTOM;
use crate::saveload::{SAVEGAME_FORMAT, SaveLoadType, SaveLoadVersion, VarTypes};
use crate::screenshot::SCREENSHOT_FORMAT_NAME;
use crate::services_assert::shared;
use crate::session::game_mode;
use crate::settings_internal::{
    Body, IntSettingDesc, Limits, SettingCategory, SettingDesc, SettingFlag, SettingFlags,
    StringSettingDesc, WindowPreferences as WindowDesc,
};
use crate::settings_table::{
    can_change_timetable_mode, can_update_service_interval, change_minutes_per_year,
    change_timekeeping_units, check_dynamic_engines, check_freeform_edges, check_max_height_level,
    check_road_side, convert_landscape, difficulty_noise_change, get_default_service_interval,
    get_minutes_per_year_range, get_service_interval_range, invalidate_company_livery_window,
    invalidate_newgrf_change_windows, max_no_ais_change, max_vehicles_changed,
    network_server_update_game_info, redraw_smallmap, reinit_all_windows,
    replace_asterisk_with_empty_password, reset_signal_variant,
    road_veh_acceleration_model_changed, road_veh_slope_steepness_changed,
    service_interval_settings_value_text, setting_help_wallclock, setting_title_wallclock,
    settings_disable_elrail, settings_value_absolute, settings_value_velocity_unit,
    sprite_zoom_min_changed, station_catchment_changed, station_spread_changed,
    town_founding_changed, train_acceleration_model_changed, train_slope_steepness_changed,
    update_all_service_interval, update_client_config_values, update_consists,
    update_freeform_edges, update_linkgraph_colours, update_newgrf_config_palette,
    update_service_interval, v_position_main_toolbar, v_position_statusbar, zoom_min_max_changed,
};
use crate::settings_type::{
    BorderFlagPresets, ClientSettings, CompanySettings, GameSettings, IndustryDensity,
    LinkGraphSettings, OLD_DIFF_LEVEL, OLD_UNITS, OLD_VDS, ParticipateSurvey, PlaceHouses,
    RightClickClose, SETTINGS_CLIENT, ScrollWheelScrollingSetting, SettingsProfile,
    TimekeepingUnits, UseRelayService, VehicleDefaultSettings, ViewportScrollMode, settings_game,
};
use crate::spritecache::SPRITE_CACHE_SIZE;
use crate::station_type::StationFacility;
use crate::strings::CONFIG_LANGUAGE_FILE;
use crate::textbuf_gui::KEYBOARD_OPT;
use crate::timer_game_calendar::CalendarTime;
use crate::town::update_all_town_virt_coords;
use crate::town_type::{TownCargoGenMode, TownFounding, TownLayout};
use crate::transparency::{
    DISPLAY_OPT, FACILITY_DISPLAY_OPT, INVISIBILITY_OPT, TRANSPARENCY_LOCK, TRANSPARENCY_OPT,
};
use crate::vehicle_gui::VehicleInvalidateWindowData;
use crate::vehicle_type::VehicleType;
#[cfg(all(windows, not(openttd_dedicated)))]
use crate::video_driver::WINDOW_MAXIMIZE;
use crate::video_driver::{VIDEO_HW_ACCEL, VIDEO_VSYNC};
use crate::window_func::{
    close_window_by_class, close_window_by_id, invalidate_window_classes_data,
    invalidate_window_data, set_window_classes_dirty, set_window_dirty,
};
use crate::window_gui::setup_widget_dimensions;
use crate::window_type::{WindowClass, WindowNumber};
use crate::zoom_type::{self, ZoomLevel};
use crate::{company_type, livery, map_type, network_config, network_type, order_func};
use crate::{pathfinder_type, tile_type};
use std::ffi::c_void;
use std::mem::offset_of;

/// The constants of the rows.
macro_rules! constants {
    ($($(#[$meta:meta])* $name:ident = $value:expr;)*) => {
        $($(#[$meta])*
        const $name: i64 = $value as i64;)*
    };
}
constants! {
    BFP_INFINITE_WATER = BorderFlagPresets::BFP_INFINITE_WATER.to_underlying();
    BFP_RANDOM = BorderFlagPresets::BFP_RANDOM.to_underlying();
    COLOUR_END = Colours::COLOUR_END.to_underlying();
    CURRENCY_END = Currencies::CURRENCY_END.to_underlying();
    CUSTOM_SEA_LEVEL_MAX_PERCENTAGE = genworld::CUSTOM_SEA_LEVEL_MAX_PERCENTAGE;
    CUSTOM_SEA_LEVEL_MIN_PERCENTAGE = genworld::CUSTOM_SEA_LEVEL_MIN_PERCENTAGE;
    CalendarTime_DEF_END_YEAR = CalendarTime::DEF_END_YEAR.base();
    CalendarTime_DEF_MINUTES_PER_YEAR = CalendarTime::DEF_MINUTES_PER_YEAR;
    CalendarTime_DEF_START_YEAR = CalendarTime::DEF_START_YEAR.base();
    CalendarTime_FROZEN_MINUTES_PER_YEAR = CalendarTime::FROZEN_MINUTES_PER_YEAR;
    CalendarTime_MAX_MINUTES_PER_YEAR = CalendarTime::MAX_MINUTES_PER_YEAR;
    CalendarTime_MAX_YEAR = CalendarTime::MAX_YEAR.base();
    CalendarTime_MIN_YEAR = CalendarTime::MIN_YEAR.base();
    DEF_CARGO_SCALE = economy_type::DEF_CARGO_SCALE;
    DEF_DESERT_COVERAGE = tile_type::DEF_DESERT_COVERAGE;
    DEF_SERVINT_DAYS_AIRCRAFT = order_func::DEF_SERVINT_DAYS_AIRCRAFT;
    DEF_SERVINT_DAYS_ROADVEH = order_func::DEF_SERVINT_DAYS_ROADVEH;
    DEF_SERVINT_DAYS_SHIPS = order_func::DEF_SERVINT_DAYS_SHIPS;
    DEF_SERVINT_DAYS_TRAINS = order_func::DEF_SERVINT_DAYS_TRAINS;
    DEF_SNOWLINE_HEIGHT = tile_type::DEF_SNOWLINE_HEIGHT;
    DEF_SNOW_COVERAGE = tile_type::DEF_SNOW_COVERAGE;
    DO_FULL_ANIMATION = DisplayOptions::DO_FULL_ANIMATION.to_underlying();
    DO_FULL_DETAIL = DisplayOptions::DO_FULL_DETAIL.to_underlying();
    DO_SHOW_COMPETITOR_SIGNS = DisplayOptions::DO_SHOW_COMPETITOR_SIGNS.to_underlying();
    DO_SHOW_SIGNS = DisplayOptions::DO_SHOW_SIGNS.to_underlying();
    DO_SHOW_STATION_NAMES = DisplayOptions::DO_SHOW_STATION_NAMES.to_underlying();
    DO_SHOW_TOWN_NAMES = DisplayOptions::DO_SHOW_TOWN_NAMES.to_underlying();
    DO_SHOW_WAYPOINT_NAMES = DisplayOptions::DO_SHOW_WAYPOINT_NAMES.to_underlying();
    DT_BEGIN = DistributionType::DT_BEGIN.to_underlying();
    DT_MANUAL = DistributionType::DT_MANUAL.to_underlying();
    DT_MAX = DistributionType::DT_MAX.to_underlying();
    DT_MAX_NONSYMMETRIC = DistributionType::DT_MAX_NONSYMMETRIC.to_underlying();
    DT_MIN = DistributionType::DT_MIN.to_underlying();
    ET_BEGIN = EconomyType::ET_BEGIN.to_underlying();
    ET_END = EconomyType::ET_END.to_underlying();
    ET_SMOOTH = EconomyType::ET_SMOOTH.to_underlying();
    GENERATE_NEW_SEED = genworld::GENERATE_NEW_SEED;
    ID_END = IndustryDensity::ID_END.to_underlying();
    ID_NORMAL = IndustryDensity::ID_NORMAL.to_underlying();
    LIT_ALL = livery::LIT_ALL;
    LIT_NONE = livery::LIT_NONE;
    LOAN_INTERVAL = economy_type::LOAN_INTERVAL;
    MAP_HEIGHT_LIMIT_AUTO_MINIMUM = genworld::MAP_HEIGHT_LIMIT_AUTO_MINIMUM;
    MAX_CARGO_SCALE = economy_type::MAX_CARGO_SCALE;
    MAX_CLIENTS = network_type::MAX_CLIENTS;
    MAX_COMPANIES = company_type::MAX_COMPANIES;
    MAX_COMPETITORS_INTERVAL = company_type::MAX_COMPETITORS_INTERVAL;
    MAX_INTERFACE_SCALE = zoom_type::MAX_INTERFACE_SCALE;
    MAX_MAP_HEIGHT_LIMIT = tile_type::MAX_MAP_HEIGHT_LIMIT;
    MAX_MAP_SIZE = map_type::MAX_MAP_SIZE;
    MAX_MAP_SIZE_BITS = map_type::MAX_MAP_SIZE_BITS;
    MAX_SERVINT_DAYS = order_func::MAX_SERVINT_DAYS;
    MAX_SNOWLINE_HEIGHT = tile_type::MAX_SNOWLINE_HEIGHT;
    MAX_TILE_HEIGHT = tile_type::MAX_TILE_HEIGHT;
    MIN_CARGO_SCALE = economy_type::MIN_CARGO_SCALE;
    MIN_COMPETITORS_INTERVAL = company_type::MIN_COMPETITORS_INTERVAL;
    MIN_CUSTOM_TERRAIN_TYPE = tile_type::MIN_CUSTOM_TERRAIN_TYPE;
    MIN_HEIGHTMAP_HEIGHT = tile_type::MIN_HEIGHTMAP_HEIGHT;
    MIN_MAP_HEIGHT_LIMIT = tile_type::MIN_MAP_HEIGHT_LIMIT;
    MIN_MAP_SIZE_BITS = map_type::MIN_MAP_SIZE_BITS;
    MIN_SERVINT_MINUTES = order_func::MIN_SERVINT_MINUTES;
    MIN_SNOWLINE_HEIGHT = tile_type::MIN_SNOWLINE_HEIGHT;
    NETWORK_ADMIN_PORT = network_config::NETWORK_ADMIN_PORT;
    NETWORK_DEFAULT_PORT = network_config::NETWORK_DEFAULT_PORT;
    NUM_TLS = TownLayout::NUM_TLS.to_underlying();
    PH_ALLOWED_CONSTRUCTED = PlaceHouses::PH_ALLOWED_CONSTRUCTED.to_underlying();
    PH_FORBIDDEN = PlaceHouses::PH_FORBIDDEN.to_underlying();
    PS_ASK = ParticipateSurvey::PS_ASK.to_underlying();
    PS_YES = ParticipateSurvey::PS_YES.to_underlying();
    RCC_NO = RightClickClose::RCC_NO.to_underlying();
    RCC_YES_EXCEPT_STICKY = RightClickClose::RCC_YES_EXCEPT_STICKY.to_underlying();
    SERVER_GAME_TYPE_INVITE_ONLY = network_type::ServerGameType::SERVER_GAME_TYPE_INVITE_ONLY.to_underlying();
    SERVER_GAME_TYPE_LOCAL = network_type::ServerGameType::SERVER_GAME_TYPE_LOCAL.to_underlying();
    SIGNAL_CYCLE_ALL = SignalCycleSettings::SIGNAL_CYCLE_ALL.to_underlying();
    SIGNAL_CYCLE_GROUP = SignalCycleSettings::SIGNAL_CYCLE_GROUP.to_underlying();
    SP_CUSTOM = SettingsProfile::SP_CUSTOM.to_underlying();
    SP_EASY = SettingsProfile::SP_EASY.to_underlying();
    STATION_FACILITY_GHOST = StationFacility::STATION_FACILITY_GHOST.to_underlying();
    SWS_OFF = ScrollWheelScrollingSetting::SWS_OFF.to_underlying();
    SWS_ZOOM_MAP = ScrollWheelScrollingSetting::SWS_ZOOM_MAP.to_underlying();
    StationFacility_Airport = StationFacility::Airport.to_underlying();
    StationFacility_BusStop = StationFacility::BusStop.to_underlying();
    StationFacility_Dock = StationFacility::Dock.to_underlying();
    StationFacility_Train = StationFacility::Train.to_underlying();
    StationFacility_TruckStop = StationFacility::TruckStop.to_underlying();
    TCGM_BEGIN = TownCargoGenMode::TCGM_BEGIN.to_underlying();
    TCGM_BITCOUNT = TownCargoGenMode::TCGM_BITCOUNT.to_underlying();
    TCGM_END = TownCargoGenMode::TCGM_END.to_underlying();
    TF_BEGIN = TownFounding::TF_BEGIN.to_underlying();
    TF_END = TownFounding::TF_END.to_underlying();
    TF_FORBIDDEN = TownFounding::TF_FORBIDDEN.to_underlying();
    TGEN_SMOOTHNESS_BEGIN = TgenSmoothness::TGEN_SMOOTHNESS_BEGIN.to_underlying();
    TGEN_SMOOTHNESS_END = TgenSmoothness::TGEN_SMOOTHNESS_END.to_underlying();
    TILE_HEIGHT = tile_type::TILE_HEIGHT;
    TKU_CALENDAR = TimekeepingUnits::TKU_CALENDAR.to_underlying();
    TKU_WALLCLOCK = TimekeepingUnits::TKU_WALLCLOCK.to_underlying();
    TL_BEGIN = TownLayout::TL_BEGIN.to_underlying();
    TL_ORIGINAL = TownLayout::TL_ORIGINAL.to_underlying();
    UINT16_MAX = u16::MAX;
    UINT32_MAX = u32::MAX;
    UINT8_MAX = u8::MAX;
    URS_ALLOW = UseRelayService::URS_ALLOW.to_underlying();
    URS_ASK = UseRelayService::URS_ASK.to_underlying();
    VSM_MAP_LMB = ViewportScrollMode::VSM_MAP_LMB.to_underlying();
    #[cfg(unix)]
    VSM_MAP_RMB = ViewportScrollMode::VSM_MAP_RMB.to_underlying();
    VSM_VIEWPORT_RMB_FIXED = ViewportScrollMode::VSM_VIEWPORT_RMB_FIXED.to_underlying();
    YAPF_TILE_LENGTH = pathfinder_type::YAPF_TILE_LENGTH;
    ZoomLevel_Max = ZoomLevel::Max.to_underlying();
    ZoomLevel_Min = ZoomLevel::Min.to_underlying();
    ZoomLevel_Normal = ZoomLevel::Normal.to_underlying();
    ZoomLevel_Out2x = ZoomLevel::Out2x.to_underlying();
}

/// A constant that the original has as an `int` or a `uint`.
#[expect(
    clippy::cast_possible_wrap,
    reason = "the constructors take each `NETWORK_*_LENGTH`, far below `INT32_MAX`, as `uint32_t max_length`"
)]
const fn length(value: usize) -> i64 {
    value as i64
}

const NETWORK_CLIENT_NAME_LENGTH: i64 = length(network_config::NETWORK_CLIENT_NAME_LENGTH);
const NETWORK_INVITE_CODE_LENGTH: i64 = length(network_config::NETWORK_INVITE_CODE_LENGTH);
const NETWORK_INVITE_CODE_SECRET_LENGTH: i64 =
    length(network_config::NETWORK_INVITE_CODE_SECRET_LENGTH);
const NETWORK_NAME_LENGTH: i64 = length(network_config::NETWORK_NAME_LENGTH);
const NETWORK_PASSWORD_LENGTH: i64 = length(network_config::NETWORK_PASSWORD_LENGTH);
const NETWORK_SECRET_KEY_LENGTH: i64 = length(network_config::NETWORK_SECRET_KEY_LENGTH);

/// `to_underlying(value)` of a constant that is an integer already.
const fn to_underlying(value: i64) -> i64 {
    value
}

/// The value of an `EnumBitSet` with these elements.
const fn flag_set(elements: &[i64]) -> i64 {
    let mut set = 0;
    let mut i = 0;
    while i < elements.len() {
        set |= 1 << elements[i];
        i += 1;
    }
    set
}

/// The conversion of a row's value to a descriptor's `int32_t`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`IntSettingDesc` stores the constants in `int32_t` members; `GENERATE_NEW_SEED` wraps"
)]
const fn int(value: i64) -> i32 {
    value as i32
}

/// The conversion of a row's value to a descriptor's `uint32_t`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "`IntSettingDesc` stores the maximum in a `uint32_t` member"
)]
const fn uint(value: i64) -> u32 {
    value as u32
}

/// `static_assert(holds)`: evaluating a row, a constant, stops the build at an index past the end.
const fn require(holds: bool) {
    let () = [()][!holds as usize];
}

/// `static_assert(max <= MAX_$type)`: the maximum of a row fits its variable.
const fn valid_max(max: i64, conv: VarTypes) -> i64 {
    let bits = match var_size(conv) {
        1 => 8,
        2 => 16,
        _ => 32,
    };
    let signed = matches!(
        conv,
        VarTypes::SLE_INT8 | VarTypes::SLE_INT16 | VarTypes::SLE_INT32
    );
    // The maximum exceeds its storage size.
    require(max < 1 << (bits - signed as u32));
    max
}

/// Where a row's variable is: `address(object, offset)`.
#[derive(Clone, Copy)]
struct Place {
    address: crate::saveload::descriptor::SaveLoadAddrProc,
    offset: usize,
    size: usize,
}

/// `sizeof` of the member that `_member` projects.
const fn size_of_member<T, M>(_member: fn(&T) -> &M) -> usize {
    size_of::<M>()
}
/// `sizeof` of a global.
const fn size_of_global<T>(_global: &GameState<T>) -> usize {
    size_of::<T>()
}
/// `sizeof` of an element of a global array.
const fn size_of_element<T, const N: usize>(_global: &GameState<[T; N]>) -> usize {
    size_of::<T>()
}

/// A member of the object the table is for, or of the record `$inner` in its member `$outer`,
/// which is one [`std::cell::Cell`].
macro_rules! member {
    ($record:ident, $($field:ident).+) => {
        Place {
            address: member_address,
            offset: offset_of!($record, $($field).+),
            size: size_of_member::<$record, _>(|record| &record.$($field).+),
        }
    };
    ($record:ident, $($field:ident).+ [$index:literal]) => {{
        let size = size_of_member::<$record, _>(|record| &record.$($field).+[$index]);
        Place {
            address: member_address,
            offset: offset_of!($record, $($field).+) + $index * size,
            size,
        }
    }};
    ($record:ident, $outer:ident : $inner:ident, $field:ident) => {
        Place {
            address: member_address,
            offset: offset_of!($record, $outer) + offset_of!($inner, $field),
            size: size_of_member::<$inner, _>(|record| &record.$field),
        }
    };
}

/// A global, an element of a global array, or a member of the record `$record` in a global.
macro_rules! global {
    (@ $global:ident, $offset:expr, $size:expr) => {{
        extern "C" fn address(_: *mut c_void, offset: usize) -> *mut c_void {
            $global.get().cast::<c_void>().wrapping_byte_add(offset)
        }
        Place { address, offset: $offset, size: $size }
    }};
    ($global:ident) => { global!(@ $global, 0, size_of_global(&$global)) };
    ($global:ident [$index:literal]) => {
        global!(@ $global, $index * size_of_element(&$global), size_of_element(&$global))
    };
    ($global:ident : $record:ident, $($field:ident).+) => {
        global!(
            @ $global,
            offset_of!($record, $($field).+),
            size_of_member::<$record, _>(|record| &record.$($field).+)
        )
    };
}

/// The save/load description of a row.
const fn save(
    name: &'static [u8],
    cmd: SaveLoadType,
    place: Place,
    conv: VarTypes,
    length: usize,
    from: SaveLoadVersion,
    to: SaveLoadVersion,
) -> SaveLoad {
    let fits = match cmd {
        SaveLoadType::SL_VAR => var_size(conv) == place.size,
        // Partial load of array is permitted.
        SaveLoadType::SL_ARR => var_size(conv) > 0 && var_size(conv) * length <= place.size,
        SaveLoadType::SL_RUSTSTR => size_of::<NativeVec<u8>>() == place.size,
        _ => false,
    };
    // The type does not match its variable.
    require(fits);
    setting_save(
        name,
        cmd,
        conv,
        length,
        (from, to),
        (place.address, place.offset),
    )
}

include!(concat!(env!("OUT_DIR"), "/settings.rs"));

// The capture holds the rows of a Linux build.
#[cfg(all(test, target_os = "linux"))]
mod tests;
