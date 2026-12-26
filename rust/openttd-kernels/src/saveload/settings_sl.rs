/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Handles the saveload part of the settings (`saveload/settings_sl.cpp`): the `OPTS` and `PATS`
//! chunks, whose rows come from the setting tables, with the reset of the settings before a load
//! (`ResetSettings` of `saveload.cpp`).
//!
//! The codec's serialized thread alone runs these, with the game-state mutex. A row's address is
//! in a settings record, which every member of is a cell, or in a static; no borrow of one spans
//! a codec call.

use super::chunks::{RustChunkHandler, chunk};
use super::descriptor::{SaveLoad, SaveLoadCompat, slc_null, slc_var};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    OpenTTDSaveLoadServices, SaveLoadVersion, Status, corrupt, iterate_array, set_array_index,
    version_before,
};
use crate::game_state::GameState;
use crate::settings::{get_save_load_setting_table, get_setting_from_name};
use crate::settings_internal::{SettingDesc, SettingFlag};
use crate::settings_table::{network_server, networking};
use crate::settings_type::{GameSettings, settings_game, settings_newgame};
use crate::table::settings::{OLD_DIFF_SETTINGS, OLD_GAMEOPT_SETTINGS};
use std::ffi::c_void;

/// `GAME_DIFFICULTY_NUM`: the number of old difficulty settings.
const GAME_DIFFICULTY_NUM: usize = 18;

/// `_old_diff_custom`: the old difficulty settings as a configuration or a savegame lists them.
pub(crate) static OLD_DIFF_CUSTOM: GameState<[u16; GAME_DIFFICULTY_NUM]> =
    GameState::new([0; GAME_DIFFICULTY_NUM]);

/// The address of a settings record, as the object of its rows.
fn object_of(settings: &GameSettings) -> *mut c_void {
    std::ptr::from_ref(settings).cast_mut().cast()
}

/// `PrepareOldDiffCustom`: prepare for reading and old `diff_custom` by zero-ing the memory.
#[expect(unsafe_code, reason = "stores to the module's static")]
pub(crate) fn prepare_old_diff_custom() {
    // SAFETY: The module's contract.
    unsafe { OLD_DIFF_CUSTOM.get().write([0; GAME_DIFFICULTY_NUM]) };
}

/// `HandleOldDiffCustom`: reading of the old `diff_custom` array and transforming it to the new
/// format. `savegame` is it read from the config or savegame. In the latter case we are sure
/// there is an array; in the former case we have to check that.
#[expect(unsafe_code, reason = "loads the module's static")]
pub(crate) fn handle_old_diff_custom(savegame: bool) {
    // SAFETY: The module's contract; nothing below stores to the static.
    let old_diff_custom = unsafe { OLD_DIFF_CUSTOM.get().read() };

    /* Savegames before v4 didn't have "town_council_tolerance" in savegame yet. */
    let has_no_town_council_tolerance = savegame && version_before(SaveLoadVersion::SLV_4);
    let options_to_load = GAME_DIFFICULTY_NUM - usize::from(has_no_town_council_tolerance);

    /* If we did read to old_diff_custom, then at least one value must be non 0. */
    if !savegame
        && old_diff_custom[..options_to_load]
            .iter()
            .all(|&option| option == 0)
    {
        return;
    }

    let object = object_of(if savegame {
        settings_game()
    } else {
        settings_newgame()
    });

    /* Iterate over all the old difficulty settings, and convert the list-value to the new setting. */
    let mut options = old_diff_custom.into_iter();
    for &name in OLD_DIFF_SETTINGS {
        if has_no_town_council_tolerance && name == b"town_council_tolerance" {
            continue;
        }

        let option = i32::from(options.next().unwrap_or_default());
        let fullname = [b"difficulty.", name].concat();

        /* Some settings are no longer in use; skip reading those. */
        let Some(sd) = get_setting_from_name(&fullname) else {
            continue;
        };

        let value = (if name == b"max_loan" { 1000 } else { 1 }) * option;
        sd.make_value_valid_and_write(object, value);
    }
}

/// Whether a network client keeps its own value of the setting.
fn client_keeps(sd: &SettingDesc) -> bool {
    sd.test(SettingFlag::NoNetworkSync) && networking() && !network_server()
}

/// `GetSettingsDesc`: get the `SaveLoad` description for the `SettingTable`. `is_loading` is true
/// iff the `SaveLoad` table is for loading.
fn get_settings_desc(
    settings: impl Iterator<Item = &'static SettingDesc>,
    is_loading: bool,
) -> Vec<SaveLoad> {
    let mut saveloads = Vec::new();
    for sd in settings {
        if sd.test(SettingFlag::NotInSave) {
            continue;
        }

        if is_loading && client_keeps(sd) {
            if version_before(SaveLoadVersion::SLV_TABLE_CHUNKS) {
                /* We don't want to read this setting, so we do need to skip over it. */
                saveloads.push(sd.save.skipped());
            }
            continue;
        }

        saveloads.push(sd.save.copy());
    }

    saveloads
}

/// `LoadSettings`: load handler for settings. `object` is a pointer to a struct which is getting
/// loaded.
fn load_settings(
    services: &OpenTTDSaveLoadServices,
    settings: impl Iterator<Item = &'static SettingDesc> + Clone,
    object: *mut c_void,
    compat: &[SaveLoadCompat],
) -> Status {
    let slt = sl_compat_table_header(services, &get_settings_desc(settings.clone(), true), compat)?;

    let array = !version_before(SaveLoadVersion::SLV_RIFF_TO_ARRAY);
    if array && iterate_array(services)? == -1 {
        return Ok(());
    }
    sl_object(services, object, &slt)?;
    if array && iterate_array(services)? != -1 {
        return Err(corrupt("Too many settings entries"));
    }

    /* Ensure all IntSettings are valid (min/max could have changed between versions etc). */
    for sd in settings {
        if sd.test(SettingFlag::NotInSave) || client_keeps(sd) || !sd.save.is_currently_valid() {
            continue;
        }

        if sd.int().is_some() {
            sd.make_value_valid_and_write(object, sd.read_int(object));
        }
    }
    Ok(())
}

/// `SaveSettings`: save handler for settings. `object` is a pointer to a struct which is getting
/// saved.
fn save_settings(
    services: &OpenTTDSaveLoadServices,
    settings: impl Iterator<Item = &'static SettingDesc>,
    object: *mut c_void,
) -> Status {
    let slt = get_settings_desc(settings, false);

    sl_table_header(services, &slt)?;

    set_array_index(0);
    sl_object(services, object, &slt)
}

/// `ResetSettings`: reset all settings to their default, so any settings missing in the savegame
/// are their default, and not "value of last game". `AfterLoad` might still fix up values to
/// become non-default, depending on the saveload version.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_reset_settings() {
    for sd in get_save_load_setting_table() {
        if sd.test(SettingFlag::NotInSave) || client_keeps(sd) {
            continue;
        }

        sd.reset_to_default(object_of(settings_game()));
    }
}

/// `OPTSChunkHandler`.
pub(crate) struct Opts;
pub(crate) static OPTS: Opts = Opts;

impl RustChunkHandler for Opts {
    chunk!(b"OPTS", CH_READONLY);

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        /* Copy over default setting since some might not get loaded in
         * a networking environment. This ensures for example that the local
         * autosave-frequency stays when joining a network-server */
        prepare_old_diff_custom();
        load_settings(
            services,
            OLD_GAMEOPT_SETTINGS.iter(),
            object_of(settings_game()),
            &GAMEOPT_SL_COMPAT,
        )?;
        handle_old_diff_custom(true);
        Ok(())
    }
}

/// `PATSChunkHandler`.
pub(crate) struct Pats;
pub(crate) static PATS: Pats = Pats;

impl RustChunkHandler for Pats {
    chunk!(b"PATS", CH_TABLE);

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        load_settings(
            services,
            get_save_load_setting_table(),
            object_of(settings_game()),
            &SETTINGS_SL_COMPAT,
        )
    }

    #[expect(
        unsafe_code,
        reason = "stores to the preview's addresses, which C++ binds for the process"
    )]
    fn load_check(&self, services: &OpenTTDSaveLoadServices, _len: usize) -> Status {
        let settings = GameSettings::zeroed();
        load_settings(
            services,
            get_save_load_setting_table(),
            object_of(&settings),
            &SETTINGS_SL_COMPAT,
        )?;
        /* We're only interested in landscape and starting year. */
        // SAFETY: `_load_check_data`, which lives for the process.
        unsafe {
            let addresses = &*services.date_addresses;
            addresses
                .load_check_landscape
                .write(settings.game_creation.landscape.get());
            addresses
                .load_check_starting_year
                .write(settings.game_creation.starting_year.get().base());
        }
        Ok(())
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        save_settings(
            services,
            get_save_load_setting_table(),
            object_of(settings_game()),
        )
    }
}

/// `_gameopt_sl_compat`: original field order for `_gameopt`.
static GAMEOPT_SL_COMPAT: [SaveLoadCompat; 10] = [
    slc_var(b"diff_custom"),
    slc_var(b"diff_level"),
    slc_var(b"locale.currency"),
    slc_var(b"units"),
    slc_var(b"game_creation.town_name"),
    slc_var(b"game_creation.landscape"),
    slc_var(b"game_creation.snow_line_height"),
    slc_null(1, SaveLoadVersion::SLV_22, SaveLoadVersion::SLV_165),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_23),
    slc_var(b"vehicle.road_side"),
];

/// `_settings_sl_compat`: original field order for `_settings`.
static SETTINGS_SL_COMPAT: [SaveLoadCompat; 217] = [
    slc_var(b"difficulty.max_no_competitors"),
    slc_null(1, SaveLoadVersion::SLV_97, SaveLoadVersion::SLV_110),
    slc_var(b"difficulty.number_towns"),
    slc_var(b"difficulty.industry_density"),
    slc_var(b"difficulty.max_loan"),
    slc_var(b"difficulty.initial_interest"),
    slc_var(b"difficulty.vehicle_costs"),
    slc_var(b"difficulty.competitor_speed"),
    slc_null(1, SaveLoadVersion::SLV_97, SaveLoadVersion::SLV_110),
    slc_var(b"difficulty.vehicle_breakdowns"),
    slc_var(b"difficulty.subsidy_multiplier"),
    slc_var(b"difficulty.subsidy_duration"),
    slc_var(b"difficulty.construction_cost"),
    slc_var(b"difficulty.terrain_type"),
    slc_var(b"difficulty.quantity_sea_lakes"),
    slc_var(b"difficulty.economy"),
    slc_var(b"difficulty.line_reverse_mode"),
    slc_var(b"difficulty.disasters"),
    slc_var(b"difficulty.town_council_tolerance"),
    slc_var(b"diff_level"),
    slc_var(b"game_creation.town_name"),
    slc_var(b"game_creation.landscape"),
    slc_null(1, SaveLoadVersion::SLV_97, SaveLoadVersion::SLV_164),
    slc_var(b"vehicle.road_side"),
    slc_var(b"construction.map_height_limit"),
    slc_var(b"game_creation.heightmap_height"),
    slc_var(b"construction.build_on_slopes"),
    slc_var(b"construction.command_pause_level"),
    slc_var(b"construction.terraform_per_64k_frames"),
    slc_var(b"construction.terraform_frame_burst"),
    slc_var(b"construction.clear_per_64k_frames"),
    slc_var(b"construction.clear_frame_burst"),
    slc_var(b"construction.tree_per_64k_frames"),
    slc_var(b"construction.tree_frame_burst"),
    slc_var(b"construction.autoslope"),
    slc_var(b"construction.extra_dynamite"),
    slc_var(b"construction.max_bridge_length"),
    slc_var(b"construction.max_bridge_height"),
    slc_var(b"construction.max_tunnel_length"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_159),
    slc_var(b"construction.train_signal_side"),
    slc_var(b"station.never_expire_airports"),
    slc_var(b"economy.town_layout"),
    slc_var(b"economy.allow_town_roads"),
    slc_var(b"economy.found_town"),
    slc_var(b"economy.allow_town_level_crossings"),
    slc_var(b"economy.town_cargogen_mode"),
    slc_var(b"linkgraph.recalc_interval"),
    slc_var(b"linkgraph.recalc_time"),
    slc_var(b"linkgraph.distribution_pax"),
    slc_var(b"linkgraph.distribution_mail"),
    slc_var(b"linkgraph.distribution_armoured"),
    slc_var(b"linkgraph.distribution_default"),
    slc_var(b"linkgraph.accuracy"),
    slc_var(b"linkgraph.demand_distance"),
    slc_var(b"linkgraph.demand_size"),
    slc_var(b"linkgraph.short_path_saturation"),
    slc_var(b"vehicle.train_acceleration_model"),
    slc_var(b"vehicle.roadveh_acceleration_model"),
    slc_var(b"vehicle.train_slope_steepness"),
    slc_var(b"vehicle.roadveh_slope_steepness"),
    slc_var(b"pf.forbid_90_deg"),
    slc_var(b"vehicle.max_train_length"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_159),
    slc_var(b"vehicle.smoke_amount"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_159),
    slc_var(b"pf.roadveh_queue"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_87),
    slc_null(3, SaveLoadVersion::SLV_28, SaveLoadVersion::SLV_87),
    slc_null(
        3,
        SaveLoadVersion::SLV_87,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    slc_var(b"vehicle.never_expire_vehicles"),
    slc_var(b"vehicle.max_trains"),
    slc_var(b"vehicle.max_roadveh"),
    slc_var(b"vehicle.max_aircraft"),
    slc_var(b"vehicle.max_ships"),
    slc_var(b"vehicle.servint_ispercent"),
    slc_var(b"vehicle.servint_trains"),
    slc_var(b"vehicle.servint_roadveh"),
    slc_var(b"vehicle.servint_ships"),
    slc_var(b"vehicle.servint_aircraft"),
    slc_var(b"order.no_servicing_if_no_breakdowns"),
    slc_var(b"vehicle.wagon_speed_limits"),
    slc_var(b"vehicle.disable_elrails"),
    slc_var(b"vehicle.freight_trains"),
    slc_null(1, SaveLoadVersion::SLV_67, SaveLoadVersion::SLV_159),
    slc_var(b"vehicle.plane_speed"),
    slc_var(b"vehicle.dynamic_engines"),
    slc_var(b"vehicle.plane_crashes"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_159),
    slc_var(b"gui.sg_full_load_any"),
    slc_var(b"order.improved_load"),
    slc_var(b"order.selectgoods"),
    slc_var(b"gui.sg_new_nonstop"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_159),
    slc_var(b"station.station_spread"),
    slc_var(b"order.serviceathelipad"),
    slc_var(b"station.modified_catchment"),
    slc_var(b"station.serve_neutral_industries"),
    slc_var(b"order.gradual_loading"),
    slc_var(b"construction.road_stop_on_town_road"),
    slc_var(b"construction.road_stop_on_competitor_road"),
    slc_null(
        1,
        SaveLoadVersion::SLV_62,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    slc_var(b"economy.station_noise_level"),
    slc_var(b"station.distant_join_stations"),
    slc_var(b"economy.inflation"),
    slc_var(b"construction.raw_industry_construction"),
    slc_var(b"construction.industry_platform"),
    slc_var(b"economy.multiple_industry_per_town"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_141),
    slc_var(b"economy.bribe"),
    slc_var(b"economy.exclusive_rights"),
    slc_var(b"economy.fund_buildings"),
    slc_var(b"economy.fund_roads"),
    slc_var(b"economy.give_money"),
    slc_var(b"game_creation.snow_line_height"),
    slc_var(b"game_creation.snow_coverage"),
    slc_var(b"game_creation.desert_coverage"),
    slc_null(4, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_144),
    slc_var(b"game_creation.starting_year"),
    slc_null(4, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_105),
    slc_var(b"game_creation.ending_year"),
    slc_var(b"economy.type"),
    slc_null(
        1,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    slc_null(
        1,
        SaveLoadVersion::SLV_TRADING_AGE,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    slc_var(b"economy.feeder_payment_share"),
    slc_var(b"economy.town_growth_rate"),
    slc_var(b"economy.larger_towns"),
    slc_var(b"economy.initial_city_size"),
    slc_var(b"economy.mod_road_rebuild"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_107),
    slc_null(
        1,
        SaveLoadVersion::SLV_178,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    slc_var(b"ai.ai_in_multiplayer"),
    slc_var(b"ai.ai_disable_veh_train"),
    slc_var(b"ai.ai_disable_veh_roadveh"),
    slc_var(b"ai.ai_disable_veh_aircraft"),
    slc_var(b"ai.ai_disable_veh_ship"),
    slc_var(b"script.script_max_opcode_till_suspend"),
    slc_var(b"script.script_max_memory_megabytes"),
    slc_var(b"vehicle.extend_vehicle_life"),
    slc_var(b"economy.dist_local_authority"),
    slc_var(b"pf.reverse_at_signals"),
    slc_var(b"pf.wait_oneway_signal"),
    slc_var(b"pf.wait_twoway_signal"),
    slc_var(b"economy.town_noise_population[0]"),
    slc_var(b"economy.town_noise_population[1]"),
    slc_var(b"economy.town_noise_population[2]"),
    slc_var(b"economy.infrastructure_maintenance"),
    slc_var(b"pf.wait_for_pbs_path"),
    slc_var(b"pf.reserve_paths"),
    slc_var(b"pf.path_backoff_interval"),
    slc_null(
        3,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_REMOVE_OPF,
    ),
    slc_null(
        32,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    slc_null(
        8,
        SaveLoadVersion::SLV_100,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    slc_null(
        16,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    slc_null(
        4,
        SaveLoadVersion::SLV_47,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    slc_null(
        8,
        SaveLoadVersion::SLV_130,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    slc_null(
        4,
        SaveLoadVersion::SLV_131,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    slc_null(
        1,
        SaveLoadVersion::SLV_28,
        SaveLoadVersion::SLV_TABLE_CHUNKS,
    ),
    slc_var(b"pf.yapf.max_search_nodes"),
    slc_var(b"pf.yapf.rail_firstred_twoway_eol"),
    slc_var(b"pf.yapf.rail_firstred_penalty"),
    slc_var(b"pf.yapf.rail_firstred_exit_penalty"),
    slc_var(b"pf.yapf.rail_lastred_penalty"),
    slc_var(b"pf.yapf.rail_lastred_exit_penalty"),
    slc_var(b"pf.yapf.rail_station_penalty"),
    slc_var(b"pf.yapf.rail_slope_penalty"),
    slc_var(b"pf.yapf.rail_curve45_penalty"),
    slc_var(b"pf.yapf.rail_curve90_penalty"),
    slc_var(b"pf.yapf.rail_depot_reverse_penalty"),
    slc_var(b"pf.yapf.rail_crossing_penalty"),
    slc_var(b"pf.yapf.rail_look_ahead_max_signals"),
    slc_var(b"pf.yapf.rail_look_ahead_signal_p0"),
    slc_var(b"pf.yapf.rail_look_ahead_signal_p1"),
    slc_var(b"pf.yapf.rail_look_ahead_signal_p2"),
    slc_var(b"pf.yapf.rail_pbs_cross_penalty"),
    slc_var(b"pf.yapf.rail_pbs_station_penalty"),
    slc_var(b"pf.yapf.rail_pbs_signal_back_penalty"),
    slc_var(b"pf.yapf.rail_doubleslip_penalty"),
    slc_var(b"pf.yapf.rail_longer_platform_penalty"),
    slc_var(b"pf.yapf.rail_longer_platform_per_tile_penalty"),
    slc_var(b"pf.yapf.rail_shorter_platform_penalty"),
    slc_var(b"pf.yapf.rail_shorter_platform_per_tile_penalty"),
    slc_var(b"pf.yapf.road_slope_penalty"),
    slc_var(b"pf.yapf.road_curve_penalty"),
    slc_var(b"pf.yapf.road_crossing_penalty"),
    slc_var(b"pf.yapf.road_stop_penalty"),
    slc_var(b"pf.yapf.road_stop_occupied_penalty"),
    slc_var(b"pf.yapf.road_stop_bay_occupied_penalty"),
    slc_var(b"pf.yapf.maximum_go_to_depot_penalty"),
    slc_var(b"pf.yapf.ship_curve45_penalty"),
    slc_var(b"pf.yapf.ship_curve90_penalty"),
    slc_var(b"game_creation.land_generator"),
    slc_var(b"game_creation.oil_refinery_limit"),
    slc_var(b"game_creation.tgen_smoothness"),
    slc_var(b"game_creation.variety"),
    slc_var(b"game_creation.generation_seed"),
    slc_var(b"game_creation.tree_placer"),
    slc_var(b"construction.freeform_edges"),
    slc_var(b"game_creation.water_borders"),
    slc_var(b"game_creation.custom_town_number"),
    slc_var(b"construction.extra_tree_placement"),
    slc_var(b"game_creation.custom_terrain_type"),
    slc_var(b"game_creation.custom_sea_level"),
    slc_var(b"game_creation.min_river_length"),
    slc_var(b"game_creation.river_route_random"),
    slc_var(b"game_creation.amount_of_rivers"),
    slc_var(b"locale.currency"),
    slc_var(b"units"),
    slc_var(b"locale.units_velocity"),
    slc_var(b"locale.units_power"),
    slc_var(b"locale.units_weight"),
    slc_var(b"locale.units_volume"),
    slc_var(b"locale.units_force"),
    slc_var(b"locale.units_height"),
    slc_var(b"locale.digit_group_separator"),
    slc_var(b"locale.digit_group_separator_currency"),
    slc_var(b"locale.digit_decimal_separator"),
];

#[cfg(test)]
mod tests;
