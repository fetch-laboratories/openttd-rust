/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file services_settings.cpp Process-lifetime addresses of the client settings read by Rust. */
#include "../stdafx.h"
#include "abi-record-setting_addresses.h"
#include "shared_services_table.h"
#include "../gfx_type.h"
#include "../livery.h"
#include "../network/network_type.h"
#include "../settings_type.h"
#include "../safeguards.h"

static_assert(std::is_same_v<std::underlying_type_t<Colours>, uint8_t>);
static_assert(std::is_same_v<std::underlying_type_t<ParticipateSurvey>, uint8_t>);
static_assert(std::is_same_v<std::underlying_type_t<ServerGameType>, uint8_t>);
static_assert(std::is_same_v<std::underlying_type_t<ZoomLevel>, int8_t>);
static_assert(std::is_same_v<decltype(_settings_client.sound.disaster), bool>);

const OpenTTDSettingAddresses _rust_setting_addresses{
	.ai_developer_tools = &_settings_client.gui.ai_developer_tools,
	.ambient = &_settings_client.sound.ambient,
	.bytes_per_frame = &_settings_client.network.bytes_per_frame,
	.bytes_per_frame_burst = &_settings_client.network.bytes_per_frame_burst,
	.commands_per_frame = &_settings_client.network.commands_per_frame,
	.commands_per_frame_server = &_settings_client.network.commands_per_frame_server,
	.developer = &_settings_client.gui.developer,
	.disaster_sound = &_settings_client.sound.disaster,
	.frame_freq = &_settings_client.network.frame_freq,
	.last_newgrf_count = &_settings_client.gui.last_newgrf_count,
	.loading_indicators = &_settings_client.gui.loading_indicators,
	.lost_vehicle_warn = &_settings_client.gui.lost_vehicle_warn,
	.max_clients = &_settings_client.network.max_clients,
	.max_commands_in_queue = &_settings_client.network.max_commands_in_queue,
	.max_companies = &_settings_client.network.max_companies,
	.max_download_time = &_settings_client.network.max_download_time,
	.max_init_time = &_settings_client.network.max_init_time,
	.max_join_time = &_settings_client.network.max_join_time,
	.max_lag_time = &_settings_client.network.max_lag_time,
	.max_password_time = &_settings_client.network.max_password_time,
	.min_active_clients = &_settings_client.network.min_active_clients,
	.new_nonstop = &_settings_client.gui.new_nonstop,
	.new_year = &_settings_client.sound.new_year,
	.newgrf_default_palette = &_settings_client.gui.newgrf_default_palette,
	.old_vehicle_warn = &_settings_client.gui.old_vehicle_warn,
	.order_review_system = &_settings_client.gui.order_review_system,
	.participate_survey = reinterpret_cast<const uint8_t *>(&_settings_client.network.participate_survey),
	.pause_on_join = &_settings_client.network.pause_on_join,
	.pause_on_newgame = &_settings_client.gui.pause_on_newgame,
	.population_in_label = &_settings_client.gui.population_in_label,
	.reload_cfg = &_settings_client.network.reload_cfg,
	.server_admin_port = &_settings_client.network.server_admin_port,
	.server_game_type = reinterpret_cast<const uint8_t *>(&_settings_client.network.server_game_type),
	.server_port = &_settings_client.network.server_port,
	.sg_full_load_any = &_settings_client.gui.sg_full_load_any,
	.sg_new_nonstop = &_settings_client.gui.sg_new_nonstop,
	.show_date_in_logs = &_settings_client.gui.show_date_in_logs,
	.show_finances = &_settings_client.gui.show_finances,
	.sprite_zoom_min = reinterpret_cast<const int8_t *>(&_settings_client.gui.sprite_zoom_min),
	.starting_colour = reinterpret_cast<const uint8_t *>(&_settings_client.gui.starting_colour),
	.starting_colour_secondary = reinterpret_cast<const uint8_t *>(&_settings_client.gui.starting_colour_secondary),
	.sync_freq = &_settings_client.network.sync_freq,
	.vehicle_income_warn = &_settings_client.gui.vehicle_income_warn,
	.vehicle_sound = &_settings_client.sound.vehicle,
	.zoom_max = reinterpret_cast<const int8_t *>(&_settings_client.gui.zoom_max),
	.zoom_min = reinterpret_cast<const int8_t *>(&_settings_client.gui.zoom_min),
};
