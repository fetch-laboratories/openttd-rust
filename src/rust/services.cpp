/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file services.cpp Direct shared-world leaves for Rust game owners. */
#include "../stdafx.h"
#include "command_post_ffi.h"
#include "../source_type.h"
#include "../effectvehicle_func.h"
#include "../airport.h"
#include "town_services.h"
#include "services_ffi.h"
#include "shared_services_table.h"
#include "abi-record-setting_addresses.h"
#include "pbs_ffi.h"
#include "movement_ffi.h"
#include "services_bridge.h"
#include "services_viewport.h"
#include "station_command_ffi.h"
#include "station_catchment_ffi.h"
#include "road_command_ffi.h"
#include "road_stop_ffi.h"
#include "presentation_services.h"
#include "services_assert.h"
#include "tile_animation_services.h"
#include "vehicle_services.h"
#include "services_water.h"
#include "town_ffi.h"
#include "services_map.h"
#include "command_services.h"
#include "landscape_command_ffi.h"
#include "command_cost_native_services.h"
#include "company_services.h"
#include "company_adapter.h"
#include "company_identity_ffi.h"
#include "../object_base.h"
#include "../strings_func.h"
#include "../table/strings.h"
#include "../newgrf/newgrf_internal.h"
#include "newgrf_spritegroup_ffi.h"
#include "../aircraft.h"
#include "../airport.h"
#include "../engine_type.h"
#include "../industry_map.h"
#include "../industry.h"
#include "../bridge_map.h"
#include "services_rail.h"
#include "rail_yapf_ffi.h"
#include "services_newgrf.h"
#include "../newgrf_canal.h"
#include "../rail.h"
#include "../road.h"
#include "spec_services.hpp"
#include "newgrf_translation_table.h"
#include "services_road.h"
#include "../road_map.h"
#include "../station_map.h"
#include "../tunnelbridge_map.h"
#include "../water_map.h"
#include "../landscape.h"
#include "../viewport_func.h"
#include "../core/random_func.hpp"
#include "../depot_map.h"
#include "../bridge.h"
#include "../currency.h"
#include "../language.h"
#include "../road_func.h"
#include "../road_internal.h"
#include "../spriteloader/sprite_file_type.hpp"
#include "../pbs.h"
#include "../train.h"
#include "../linkgraph/linkgraph_type.h"
#include "../linkgraph/linkgraphjob.h"
#include "services_linkgraph.h"
#include "../company_base.h"
#include "../network/network_base.h"
#include "../network/network_internal.h"
#include "../network/network_func.h"
#include "../console_func.h"
#include "../company_func.h"
#include "../command_type.h"
#include "../command_func.h"
#include "../landscape_cmd.h"
#include "../vehicle_func.h"
#include "../vehiclelist.h"
#include "../tunnelbridge.h"
#include "../town.h"
#include "../timer/timer_game_calendar.h"
#include "../newgrf_callbacks.h"
#include "../slope_func.h"
#include "tile_type_access.hpp"
#include "../effectvehicle_func.h"
#include "clock_ffi.h"
#include "../error.h"
#include "../error_func.h"
#include "../gfx_func.h"
#include "../gui.h"
#include "../texteff.hpp"
#include "newgrf_storage_ffi.h"
#include "signal_ffi.h"
#include "debug_ffi.h"
#include "framerate_ffi.h"
#include "../framerate_type.h"
#include "encoded_adapter.hpp"
#include "news_ffi.h"
#include "window_ffi.h"
#include "../newgrf_debug.h"
#include "../vehicle_gui.h"
#include "../widgets/station_widget.h"
#include "../widgets/vehicle_widget.h"
#include "../window_func.h"
#include "services_cargo.h"
#include "../ai/ai.hpp"
#include "../game/game.hpp"
#include "../news_func.h"
#include "../script/api/script_event_types.hpp"
#include "engine_services.h"
#include "../debug.h"
#include "../newgrf.h"
#include "../newgrf_airport.h"
#include "../newgrf_airporttiles.h"
#include "../newgrf_roadstop.h"
#include "../newgrf_station.h"
#include "../safeguards.h"
static_assert(VE_OFFSET_START == 0);
static_assert(VE_OFFSET_CENTRE == 8);
static_assert(VE_TYPE_START == 4);
static_assert(VE_TYPE_DEFAULT == 0);
static_assert(VE_TYPE_STEAM == 1);
static_assert(VE_TYPE_DIESEL == 2);
static_assert(VE_TYPE_ELECTRIC == 3);
static_assert(VE_DISABLE_EFFECT == 6);
static_assert(VE_ADVANCED_EFFECT == 6);
static_assert(VE_DISABLE_WAGON_POWER == 7);
static_assert(VE_DEFAULT == 255);
static_assert(EC_STEAM == 0);
static_assert(EC_MONORAIL == 3);
static_assert(DIRDIFF_90RIGHT == 2);
static_assert(CBID_VEHICLE_VISUAL_EFFECT == 16);
static_assert(VSE_VISUAL_EFFECT == 6);

#include "settings_services.h"
#include "environment_services.h"
#include "type_availability_ffi.h"
#include "services_station.h"
#include "services_landscape.h"
#include "ground_ffi.h"
#include "../clear_map.h"
#include "../tree_map.h"
#include "../cheat_type.h"
#include "../timer/timer_game_economy.h"
#include "../economy_func.h"
#include "orders_ffi.h"
#include "tile_animation_services.h"

/* The native API exposes its existing frame; all scope selection is Rust-owned. */
ScopeResolver *ResolverObject::GetScope(VarSpriteGroupScope scope, uint8_t relative) { return RustResolverBaseScope(this, scope, relative); }

OpenTTDIndustryBuilder *RustIndustryBuilderState() noexcept { return _industry_builder.owner.get(); }

extern "C" uint64_t openttd_orders_tick_counter() noexcept
{
	return TimerGameTick::counter;
}

static CommandCost *NativeCost(OpenTTDCommandCost *cost) noexcept { return reinterpret_cast<CommandCost *>(cost); }
static const CommandCost *NativeCost(const OpenTTDCommandCost *cost) noexcept { return reinterpret_cast<const CommandCost *>(cost); }
static_assert(sizeof(CommandCost) <= sizeof(OpenTTDCommandCostStorage));
static_assert(alignof(CommandCost) <= alignof(OpenTTDCommandCostStorage));
static OpenTTDCommandCost *CostConstruct(OpenTTDCommandCostStorage *p) noexcept { return reinterpret_cast<OpenTTDCommandCost *>(std::construct_at(reinterpret_cast<CommandCost *>(p))); }
static void CostDestroy(OpenTTDCommandCost *p) noexcept { std::destroy_at(reinterpret_cast<CommandCost *>(p)); }
static void CostZero(OpenTTDCommandCost *out) noexcept { OpenTTDCommandCostZero(NativeCost(out)); }
static void CostError(OpenTTDCommandCost *out, uint32_t message) noexcept { OpenTTDCommandCostError(NativeCost(out), message); }
static void CostExpenseMoney(OpenTTDCommandCost *out, uint8_t expense, int64_t amount) noexcept { OpenTTDCommandCostExpenseMoney(NativeCost(out), static_cast<ExpensesType>(expense), Money(amount)); }
static void CostErrorParam(OpenTTDCommandCost *out, uint32_t message, uint64_t parameter) noexcept { *NativeCost(out) = CommandCostWithParam(message, parameter); }
static void CostErrorExtra(OpenTTDCommandCost *out, uint32_t message, uint32_t extra_message) noexcept { *NativeCost(out) = CommandCost(message, extra_message); }
static void CostAdd(OpenTTDCommandCost *out, OpenTTDCommandCost *item) noexcept { NativeCost(out)->AddCost(std::move(*NativeCost(item))); }
static void CostMove(OpenTTDCommandCost *out, OpenTTDCommandCost *item) noexcept { *NativeCost(out) = std::move(*NativeCost(item)); }
static void CostAmount(OpenTTDCommandCost *out, int64_t amount) noexcept { NativeCost(out)->AddCost(Money(amount)); }
static bool CostSuccess(const OpenTTDCommandCost *cost) noexcept { return OpenTTDCommandCostSuccess(NativeCost(cost)); }
static uint32_t CostErrorMessage(const OpenTTDCommandCost *cost) noexcept { return NativeCost(cost)->GetErrorMessage(); }
static int64_t CostMoney(const OpenTTDCommandCost *cost) noexcept { return NativeCost(cost)->GetCost(); }
static ExpensesType CostExpense(const OpenTTDCommandCost *cost) noexcept { return NativeCost(cost)->GetExpensesType(); }
static void CostMakeError(OpenTTDCommandCost *cost, uint32_t message) noexcept { NativeCost(cost)->MakeError(message); }
EncodedString RustEncodedString(std::string_view bytes);
/** The EncodedString whose bytes a Rust span borrows. */
static EncodedString RustEncodedString(OpenTTDByteSpan bytes) noexcept
{
	return RustEncodedString({reinterpret_cast<const char *>(bytes.data), bytes.size});
}
static void CostSetEncodedMessage(OpenTTDCommandCost *cost, OpenTTDByteSpan message) noexcept { NativeCost(cost)->SetEncodedMessage(RustEncodedString(message)); }
static void CostEncodeOwnedBy(OpenTTDCommandCost *out, uint8_t owner, uint32_t tile) noexcept { RustEncodeOwnedBy(*NativeCost(out), Owner(owner), TileIndex(tile)); }
static void CostErrorOwner(OpenTTDCommandCost *out, uint8_t owner) noexcept { NativeCost(out)->SetErrorOwner(Owner(owner)); }
const OpenTTDCommandCostServices &GetRustCommandCostServices() noexcept
{
	static const OpenTTDCommandCostServices services{
		.add = CostAdd,
		.amount = CostAmount,
		.construct = CostConstruct,
		.destroy = CostDestroy,
		.encode_owned_by = CostEncodeOwnedBy,
		.error = CostError,
		.error_extra = CostErrorExtra,
		.error_message = CostErrorMessage,
		.error_owner = CostErrorOwner,
		.error_param = CostErrorParam,
		.expense = CostExpense,
		.expense_money = CostExpenseMoney,
		.make_error = CostMakeError,
		.money = CostMoney,
		.move = CostMove,
		.set_encoded_message = CostSetEncodedMessage,
		.success = CostSuccess,
		.zero = CostZero,
	};
	return services;
}

/* Command lifecycle leaves: input and presentation only. None reenters a command;
 * allocation or error-formatting failure terminates under noexcept. */
static bool CommandShiftPressed() noexcept { return _shift_pressed; }
static void CommandErrorMessage(OpenTTDByteSpan summary_msg, int32_t x, int32_t y, const OpenTTDCommandCost *res) noexcept
{
	ShowErrorMessage(RustEncodedString(summary_msg), x, y, *const_cast<CommandCost *>(NativeCost(res)));
}
static void CommandEstimate(int64_t cost, int32_t x, int32_t y) noexcept { ShowEstimatedCostOrIncome(cost, x, y); }

const OpenTTDCommandServices &GetRustCommandServices() noexcept
{
	static const OpenTTDCommandServices services{
		.command_flags = [](uint8_t cmd) noexcept { return GetCommandFlags(static_cast<Commands>(cmd)).base(); },
		.command_name = [](uint8_t cmd) noexcept {
			std::string_view name = GetCommandName(static_cast<Commands>(cmd));
			return OpenTTDByteSpan{reinterpret_cast<const uint8_t *>(name.data()), name.size()};
		},
		.command_type = [](uint8_t cmd) noexcept { return GetCommandType(static_cast<Commands>(cmd)); },
		.command_valid = [](uint8_t cmd) noexcept { return IsValidCommand(static_cast<Commands>(cmd)); },
		.company = []() noexcept { return &GetRustCompanyServices(); },
		.cost = &GetRustCommandCostServices(),
		.error_message = CommandErrorMessage,
		.estimate = CommandEstimate,
		.finance = &GetRustCompanyFinanceServices(),
		.infrastructure_dirty = RustInfrastructureDirty,
		.landscape_commands = []() noexcept { return &GetRustLandscapeCommandServices(); },
		.rail_map = &GetRustRailMapServices(),
		.shared = &GetRustSharedServices(),
		.shift_pressed = CommandShiftPressed,
		.signals = &GetRustSignalServices(),
	};
	return services;
}

const OpenTTDEnvironmentServices &GetRustEnvironmentServices() noexcept
{
	static const OpenTTDEnvironmentServices services{.editor = OpenTTDEditor, .freeform_edges = OpenTTDFreeformEdges};
	return services;
}
const OpenTTDWaterRestorationServices &GetRustWaterRestorationServices() noexcept
{
	static const OpenTTDWaterRestorationServices services{
		.make_canal = RustMakeCanal, .make_river = RustMakeRiver,
	};
	return services;
}


static SnowLine *CreateSnowLine() noexcept { return new SnowLine(); }
static void DestroySnowLine(SnowLine *record) noexcept { delete record; }

static_assert(std::is_same_v<std::underlying_type_t<Colours>, uint8_t>);
static_assert(std::is_same_v<std::underlying_type_t<LandscapeType>, uint8_t>);
static_assert(std::is_same_v<std::underlying_type_t<EconomyType>, uint8_t>);
static_assert(std::is_same_v<std::underlying_type_t<ParticipateSurvey>, uint8_t>);
static_assert(std::is_same_v<std::underlying_type_t<ServerGameType>, uint8_t>);
static_assert(LS_DEFAULT == 0);
static_assert(sizeof(BorderFlags) == sizeof(uint8_t));
static_assert(sizeof(TimerGameCalendar::Year) == sizeof(int32_t));
static const OpenTTDSettingAddresses _rust_setting_addresses{
	.ai_disable_veh_aircraft = &_settings_game.ai.ai_disable_veh_aircraft,
	.ai_disable_veh_roadveh = &_settings_game.ai.ai_disable_veh_roadveh,
	.ai_disable_veh_ship = &_settings_game.ai.ai_disable_veh_ship,
	.ai_disable_veh_train = &_settings_game.ai.ai_disable_veh_train,
	.allow_town_level_crossings = &_settings_game.economy.allow_town_level_crossings,
	.allow_town_roads = &_settings_game.economy.allow_town_roads,
	.ambient = &_settings_client.sound.ambient,
	.amount_of_rivers = &_settings_game.game_creation.amount_of_rivers,
	.bytes_per_frame = &_settings_client.network.bytes_per_frame,
	.bytes_per_frame_burst = &_settings_client.network.bytes_per_frame_burst,
	.command_pause_level = reinterpret_cast<const uint8_t *>(&_settings_game.construction.command_pause_level),
	.commands_per_frame = &_settings_client.network.commands_per_frame,
	.commands_per_frame_server = &_settings_client.network.commands_per_frame_server,
	.competitors_interval = &_settings_game.difficulty.competitors_interval,
	.construction_cost = &_settings_game.difficulty.construction_cost,
	.crossing_tunnels = &_cheats.crossing_tunnels.value,
	.custom_industry_number = &_settings_game.game_creation.custom_industry_number,
	.custom_sea_level = &_settings_game.game_creation.custom_sea_level,
	.custom_terrain_type = &_settings_game.game_creation.custom_terrain_type,
	.desert_coverage = &_settings_game.game_creation.desert_coverage,
	.disable_elrails = &_settings_game.vehicle.disable_elrails,
	.disasters = &_settings_game.difficulty.disasters,
	.dist_local_authority = &_settings_game.economy.dist_local_authority,
	.dynamic_engines = &_settings_game.vehicle.dynamic_engines,
	.economy = &_settings_game.difficulty.economy,
	.economy_type = reinterpret_cast<const uint8_t *>(&_settings_game.economy.type),
	.extend_vehicle_life = &_settings_game.vehicle.extend_vehicle_life,
	.extra_tree_placement = &_settings_game.construction.extra_tree_placement,
	.feeder_payment_share = &_settings_game.economy.feeder_payment_share,
	.frame_freq = &_settings_client.network.frame_freq,
	.freeform_edges = &_settings_game.construction.freeform_edges,
	.freight_trains = &_settings_game.vehicle.freight_trains,
	.generation_seed = &_settings_game.game_creation.generation_seed,
	.give_money = &_settings_game.economy.give_money,
	.gradual_loading = &_settings_game.order.gradual_loading,
	.has_2cc = &_loaded_newgrf_features.has_2CC,
	.heightmap_height = &_settings_game.game_creation.heightmap_height,
	.heightmap_rotation = &_settings_game.game_creation.heightmap_rotation,
	.improved_load = &_settings_game.order.improved_load,
	.industry_cargo_scale = &_settings_game.economy.industry_cargo_scale,
	.industry_density = &_settings_game.difficulty.industry_density,
	.industry_platform = &_settings_game.construction.industry_platform,
	.infinite_money = &_settings_game.difficulty.infinite_money,
	.inflation = &_settings_game.economy.inflation,
	.infrastructure_maintenance = &_settings_game.economy.infrastructure_maintenance,
	.initial_interest = &_settings_game.difficulty.initial_interest,
	.land_generator = &_settings_game.game_creation.land_generator,
	.landscape = reinterpret_cast<const uint8_t *>(&_settings_game.game_creation.landscape),
	.limits = &_settings_game.construction.limits,
	.line_reverse_mode = &_settings_game.difficulty.line_reverse_mode,
	.loading_indicators = &_settings_client.gui.loading_indicators,
	.lost_vehicle_warn = &_settings_client.gui.lost_vehicle_warn,
	.map_height_limit = &_settings_game.construction.map_height_limit,
	.map_x = &_settings_game.game_creation.map_x,
	.map_y = &_settings_game.game_creation.map_y,
	.max_aircraft = &_settings_game.vehicle.max_aircraft,
	.max_bridge_height = &_settings_game.construction.max_bridge_height,
	.max_bridge_length = &_settings_game.construction.max_bridge_length,
	.max_clients = &_settings_client.network.max_clients,
	.max_commands_in_queue = &_settings_client.network.max_commands_in_queue,
	.max_companies = &_settings_client.network.max_companies,
	.max_download_time = &_settings_client.network.max_download_time,
	.max_init_time = &_settings_client.network.max_init_time,
	.max_join_time = &_settings_client.network.max_join_time,
	.max_lag_time = &_settings_client.network.max_lag_time,
	.max_loan = &_settings_game.difficulty.max_loan,
	.max_no_competitors = &_settings_game.difficulty.max_no_competitors,
	.max_password_time = &_settings_client.network.max_password_time,
	.max_roadveh = &_settings_game.vehicle.max_roadveh,
	.max_search_nodes = &_settings_game.pf.yapf.max_search_nodes,
	.max_ships = &_settings_game.vehicle.max_ships,
	.max_train_length = &_settings_game.vehicle.max_train_length,
	.max_trains = &_settings_game.vehicle.max_trains,
	.max_tunnel_length = &_settings_game.construction.max_tunnel_length,
	.maximum_go_to_depot_penalty = &_settings_game.pf.yapf.maximum_go_to_depot_penalty,
	.min_active_clients = &_settings_client.network.min_active_clients,
	.min_river_length = &_settings_game.game_creation.min_river_length,
	.minutes_per_calendar_year = &_settings_game.economy.minutes_per_calendar_year,
	.multiple_industry_per_town = &_settings_game.economy.multiple_industry_per_town,
	.never_expire_airports = &_settings_game.station.never_expire_airports,
	.never_expire_vehicles = &_settings_game.vehicle.never_expire_vehicles,
	.new_year = &_settings_client.sound.new_year,
	.no_servicing_if_no_breakdowns = &_settings_game.order.no_servicing_if_no_breakdowns,
	.oil_refinery_limit = &_settings_game.game_creation.oil_refinery_limit,
	.old_vehicle_warn = &_settings_client.gui.old_vehicle_warn,
	.order_review_system = &_settings_client.gui.order_review_system,
	.participate_survey = reinterpret_cast<const uint8_t *>(&_settings_client.network.participate_survey),
	.path_backoff_interval = &_settings_game.pf.path_backoff_interval,
	.pause_on_join = &_settings_client.network.pause_on_join,
	.pause_on_newgame = &_settings_client.gui.pause_on_newgame,
	.population_in_label = &_settings_client.gui.population_in_label,
	.quantity_sea_lakes = &_settings_game.difficulty.quantity_sea_lakes,
	.rail_crossing_penalty = &_settings_game.pf.yapf.rail_crossing_penalty,
	.rail_curve45_penalty = &_settings_game.pf.yapf.rail_curve45_penalty,
	.rail_curve90_penalty = &_settings_game.pf.yapf.rail_curve90_penalty,
	.rail_depot_reverse_penalty = &_settings_game.pf.yapf.rail_depot_reverse_penalty,
	.rail_doubleslip_penalty = &_settings_game.pf.yapf.rail_doubleslip_penalty,
	.rail_firstred_exit_penalty = &_settings_game.pf.yapf.rail_firstred_exit_penalty,
	.rail_firstred_penalty = &_settings_game.pf.yapf.rail_firstred_penalty,
	.rail_firstred_twoway_eol = &_settings_game.pf.yapf.rail_firstred_twoway_eol,
	.rail_lastred_exit_penalty = &_settings_game.pf.yapf.rail_lastred_exit_penalty,
	.rail_lastred_penalty = &_settings_game.pf.yapf.rail_lastred_penalty,
	.rail_longer_platform_penalty = &_settings_game.pf.yapf.rail_longer_platform_penalty,
	.rail_longer_platform_per_tile_penalty = &_settings_game.pf.yapf.rail_longer_platform_per_tile_penalty,
	.rail_look_ahead_max_signals = &_settings_game.pf.yapf.rail_look_ahead_max_signals,
	.rail_look_ahead_signal_p0 = &_settings_game.pf.yapf.rail_look_ahead_signal_p0,
	.rail_look_ahead_signal_p1 = &_settings_game.pf.yapf.rail_look_ahead_signal_p1,
	.rail_look_ahead_signal_p2 = &_settings_game.pf.yapf.rail_look_ahead_signal_p2,
	.rail_pbs_cross_penalty = &_settings_game.pf.yapf.rail_pbs_cross_penalty,
	.rail_pbs_signal_back_penalty = &_settings_game.pf.yapf.rail_pbs_signal_back_penalty,
	.rail_pbs_station_penalty = &_settings_game.pf.yapf.rail_pbs_station_penalty,
	.rail_shorter_platform_penalty = &_settings_game.pf.yapf.rail_shorter_platform_penalty,
	.rail_shorter_platform_per_tile_penalty = &_settings_game.pf.yapf.rail_shorter_platform_per_tile_penalty,
	.rail_slope_penalty = &_settings_game.pf.yapf.rail_slope_penalty,
	.rail_station_penalty = &_settings_game.pf.yapf.rail_station_penalty,
	.raw_industry_construction = &_settings_game.construction.raw_industry_construction,
	.recalc_interval = &_settings_game.linkgraph.recalc_interval,
	.reload_cfg = &_settings_client.network.reload_cfg,
	.reserve_paths = &_settings_game.pf.reserve_paths,
	.reverse_at_signals = &_settings_game.pf.reverse_at_signals,
	.river_route_random = &_settings_game.game_creation.river_route_random,
	.road_crossing_penalty = &_settings_game.pf.yapf.road_crossing_penalty,
	.road_curve_penalty = &_settings_game.pf.yapf.road_curve_penalty,
	.road_side = &_settings_game.vehicle.road_side,
	.road_slope_penalty = &_settings_game.pf.yapf.road_slope_penalty,
	.road_stop_bay_occupied_penalty = &_settings_game.pf.yapf.road_stop_bay_occupied_penalty,
	.road_stop_occupied_penalty = &_settings_game.pf.yapf.road_stop_occupied_penalty,
	.road_stop_penalty = &_settings_game.pf.yapf.road_stop_penalty,
	.roadveh_acceleration_model = &_settings_game.vehicle.roadveh_acceleration_model,
	.roadveh_queue = &_settings_game.pf.roadveh_queue,
	.se_flat_world_height = &_settings_game.game_creation.se_flat_world_height,
	.selectgoods = &_settings_game.order.selectgoods,
	.server_admin_port = &_settings_client.network.server_admin_port,
	.server_game_type = reinterpret_cast<const uint8_t *>(&_settings_client.network.server_game_type),
	.server_port = &_settings_client.network.server_port,
	.ship_curve45_penalty = &_settings_game.pf.yapf.ship_curve45_penalty,
	.ship_curve90_penalty = &_settings_game.pf.yapf.ship_curve90_penalty,
	.shore = reinterpret_cast<uint8_t *>(&_loaded_newgrf_features.shore),
	.show_finances = &_settings_client.gui.show_finances,
	.smoke_amount = &_settings_game.vehicle.smoke_amount,
	.snow_coverage = &_settings_game.game_creation.snow_coverage,
	.snow_line_height = &_settings_game.game_creation.snow_line_height,
	.starting_colour = reinterpret_cast<const uint8_t *>(&_settings_client.gui.starting_colour),
	.starting_colour_secondary = reinterpret_cast<const uint8_t *>(&_settings_client.gui.starting_colour_secondary),
	.starting_year = reinterpret_cast<const int32_t *>(&_settings_game.game_creation.starting_year),
	.station_noise_level = &_settings_game.economy.station_noise_level,
	.sync_freq = &_settings_client.network.sync_freq,
	.terrain_type = &_settings_game.difficulty.terrain_type,
	.tgen_smoothness = &_settings_game.game_creation.tgen_smoothness,
	.town_cargo_scale = &_settings_game.economy.town_cargo_scale,
	.town_council_tolerance = &_settings_game.difficulty.town_council_tolerance,
	.town_growth_rate = &_settings_game.economy.town_growth_rate,
	.train_acceleration_model = &_settings_game.vehicle.train_acceleration_model,
	.train_signal_side = &_settings_game.construction.train_signal_side,
	.tram = reinterpret_cast<uint8_t *>(&_loaded_newgrf_features.tram),
	.tree_placer = &_settings_game.game_creation.tree_placer,
	.used_liveries = &_loaded_newgrf_features.used_liveries,
	.variety = &_settings_game.game_creation.variety,
	.vehicle_breakdowns = &_settings_game.difficulty.vehicle_breakdowns,
	.vehicle_costs = &_settings_game.difficulty.vehicle_costs,
	.wagon_speed_limits = &_settings_game.vehicle.wagon_speed_limits,
	.wait_for_pbs_path = &_settings_game.pf.wait_for_pbs_path,
	.wait_oneway_signal = &_settings_game.pf.wait_oneway_signal,
	.wait_twoway_signal = &_settings_game.pf.wait_twoway_signal,
	.water_borders = reinterpret_cast<const uint8_t *>(&_settings_game.game_creation.water_borders),
};
constinit const OpenTTDMapStatics _rust_map_statics = OpenTTDNativeTileTypeAccess::Statics();


static uint32_t SharedRandom(void *) noexcept { return Random(); }
const OpenTTDStationService *OpenTTDStationActivityOwner(const OpenTTDStation *station) noexcept
{
	return RustStationServiceOwner(StationOf(station));
}

Town *OpenTTDTownShellByID(uint32_t id) noexcept
{
	return Town::Get(TownID(id));
}

void OpenTTDAssertTownGenerationContext() noexcept { assert(_game_mode == GM_EDITOR || _generating_world); }


static int32_t SharedTileZ(uint32_t tile) noexcept { return RustTileZ(TileIndex{tile}); }
static uint8_t SharedTileSlope(uint32_t tile) noexcept { return GetTileSlope(TileIndex{tile}); }
static void Shared_set_road_bits(uint32_t tile, uint8_t bits, uint8_t rtt) noexcept { SetRoadBits(TileIndex{tile}, static_cast<RoadBits>(bits), static_cast<RoadTramType>(rtt)); }
static void Shared_set_road_type(uint32_t tile, uint8_t rtt, uint8_t rt) noexcept { RustSetRoadType(TileIndex{tile}, static_cast<RoadTramType>(rtt), static_cast<RoadType>(rt)); }
static void Shared_set_road_directions(uint32_t tile, uint8_t drd) noexcept { SetDisallowedRoadDirections(TileIndex{tile}, static_cast<DisallowedRoadDirections>(drd)); }
static bool Shared_road_powered(uint8_t from, uint8_t to) noexcept { return HasPowerOnRoad(static_cast<RoadType>(from), static_cast<RoadType>(to)); }
static void SharedSetTropicZone(uint32_t tile, uint8_t zone) noexcept { SetTropicZone(TileIndex{tile}, static_cast<TropicZone>(zone)); }

static uint16_t MapSvcDepotIndex(uint32_t tile) noexcept { return GetDepotIndex(TileIndex(tile)).base(); }
static uint16_t MapSvcBridgeSpeed(uint32_t tile) noexcept { return RustBridgeSpecSpeed(RustBridgeType(tile)); }

static uint8_t SharedNextCompany(uint8_t from) noexcept
{
	/* The canonical iterator's UINT32_MAX sentinel narrows to this ABI's UINT8_MAX. */
	return static_cast<uint8_t>(RustNextCompanyID(from));
}

static OpenTTDTownState *SharedTownOwner(const OpenTTDTownHandle *town) noexcept
{
	return reinterpret_cast<const Town *>(town)->growth_owner.get();
}

OpenTTDTownState *OpenTTDTownOwnerByID(uint32_t id) noexcept
{
	return SharedTownOwner(reinterpret_cast<const OpenTTDTownHandle *>(OpenTTDTownShellByID(id)));
}

OpenTTDTownRef OpenTTDTownResolveByID(uint32_t id) noexcept
{
	Town *t = OpenTTDTownShellByID(id);
	return {.shell = t, .state = SharedTownOwner(reinterpret_cast<const OpenTTDTownHandle *>(t)), .id = static_cast<uint16_t>(id)};
}

static bool Shared_tile_valid(uint32_t tile) noexcept { return IsValidTile(TileIndex{tile}); }
static int32_t Shared_tile_max_z(uint32_t tile) noexcept { return OpenTTDTileMaxZ(TileIndex{tile}); }
static_assert(TILE_HEIGHT == 8 && TILE_SIZE == 16);
/* Values of the shared Rust header modules (tile_type.rs, slope_func.rs and the like). */
static_assert(PR_CLEAR_HOUSE == 40);
static_assert(MP_CLEAR == 0 && MP_RAILWAY == 1 && MP_ROAD == 2 && MP_HOUSE == 3 && MP_TREES == 4 && MP_STATION == 5 && MP_WATER == 6 && MP_VOID == 7 && MP_INDUSTRY == 8 && MP_TUNNELBRIDGE == 9 && MP_OBJECT == 10);
static_assert(INVALID_TILE.base() == UINT32_MAX && TILE_HEIGHT_STEP == 50 && CALLBACK_FAILED == 0xFFFF && INVALID_STRING_ID == 0xFFFF && SPECSTR_TOWNNAME_START == 0x20C0 && BUILTIN_TOWNNAME_GENERATOR_COUNT == 21 && SPECSTR_COMPANY_NAME_START == 0x70EA && SPECSTR_ANDCO_NAME == 0x70E6 && SPECSTR_PRESIDENT_NAME == 0x70E7 && MAX_LANG == 0x7F);
static_assert(CURRENCY_GBP == 0 && CURRENCY_USD == 1 && CURRENCY_EUR == 2 && CURRENCY_JPY == 3 && CURRENCY_ATS == 4 && CURRENCY_BEF == 5 && CURRENCY_CHF == 6 && CURRENCY_DEM == 8 && CURRENCY_DKK == 9 && CURRENCY_ESP == 10 && CURRENCY_FIM == 11 && CURRENCY_FRF == 12 && CURRENCY_GRD == 13 && CURRENCY_HUF == 14 && CURRENCY_ITL == 16 && CURRENCY_NLG == 17 && CURRENCY_PLN == 19 && CURRENCY_RUR == 21 && CURRENCY_SEK == 23 && CURRENCY_END == 46);
static_assert(MAX_NUM_GENDERS == 8 && MAX_NUM_CASES == 16);
static_assert(SLOPE_FLAT == 0 && SLOPE_W == 1 && SLOPE_S == 2 && SLOPE_E == 4 && SLOPE_N == 8 && SLOPE_STEEP == 0x10 && SLOPE_HALFTILE == 0x20 && SLOPE_HALFTILE_MASK == 0xE0);
static_assert(DIR_END == 8 && AXIS_Y == 1 && DIAGDIR_BEGIN == 0 && DIAGDIR_END == 4 && DIAGDIR_NE == 0 && DIAGDIR_SE == 1 && DIAGDIR_SW == 2 && DIAGDIR_NW == 3 && INVALID_DIAGDIR == 0xFF);
static_assert(DIR_N == 0 && DIR_NE == 1 && DIR_E == 2 && DIR_SE == 3 && DIR_S == 4 && DIR_SW == 5 && DIR_W == 6 && DIR_NW == 7);
static_assert(DIAGDIRDIFF_SAME == 0 && DIAGDIRDIFF_90RIGHT == 1 && DIAGDIRDIFF_REVERSE == 2 && DIAGDIRDIFF_90LEFT == 3 && DIAGDIRDIFF_END == 4);
static_assert(OWNER_TOWN.base() == 0x0F && OWNER_NONE.base() == 0x10 && OWNER_WATER.base() == 0x11 && OWNER_DEITY.base() == 0x12 && INVALID_OWNER.base() == 0xFF);
static_assert(to_underlying(DoCommandFlag::Execute) == 0 && to_underlying(DoCommandFlag::Auto) == 1 && to_underlying(DoCommandFlag::QueryCost) == 2 && to_underlying(DoCommandFlag::NoWater) == 3);
static_assert(to_underlying(DoCommandFlag::NoTestTownRating) == 4 && to_underlying(DoCommandFlag::Bankrupt) == 5 && to_underlying(DoCommandFlag::NoModifyTownRating) == 9 && to_underlying(DoCommandFlag::ForceClearTile) == 10);
static_assert(std::is_same_v<DoCommandFlags::BaseType, uint16_t>);
static_assert(INVALID_RAILTYPES.base() == UINT64_MAX && INVALID_RAILTYPE == 255);
static_assert(GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET == 4);
static_assert(NEW_STATION.base() == 0xFFFD && StationID::Invalid().base() == 0xFFFF);
static_assert(to_underlying(StationType::RailWaypoint) == 7 && to_underlying(StationType::RoadWaypoint) == 8 && to_underlying(StationType::Buoy) == 6);
static_assert(StationFacilities(StationFacility::Train).base() == 1 && StationFacilities(StationFacility::TruckStop).base() == 2 && StationFacilities(StationFacility::BusStop).base() == 4 && StationFacilities(StationFacility::Dock).base() == 16);
static_assert(MAX_LENGTH_STATION_NAME_CHARS == 32 && StationRect::ADD_TEST == 0 && StationRect::ADD_TRY == 1 && StationRect::ADD_FORCE == 2);
static_assert(CA_NONE == 0 && CA_BUS == 3 && CA_TRUCK == 3 && CA_TRAIN == 4 && CA_DOCK == 5 && CA_UNMODIFIED == 4);
static_assert(PR_BUILD_STATION_TRUCK == 13 && PR_BUILD_WAYPOINT_RAIL == 52 && PR_BUILD_WAYPOINT_BUOY == 54 && PR_CLEAR_WAYPOINT_BUOY == 55 && ROAD_STOP_TRACKBIT_FACTOR == 2);
static_assert(to_underlying(RailTileType::Normal) == 0 && TRACK_BIT_X == 1 && TRACK_BIT_Y == 2 && AXIS_END == 2);
static_assert(ROAD_X == 10 && ROAD_Y == 5);
static_assert(AXIS_X == 0 && AXIS_Y == 1 && INVALID_AXIS == 0xFF);
static_assert(PR_TERRAFORM == 21 && PR_CLEAR_CANAL == 61 && PR_CLEAR_TREES == 26);
static_assert(to_underlying(DoCommandFlag::AutoReplace) == 6 && to_underlying(DoCommandFlag::NoCargoCapacityCheck) == 7);
static_assert(to_underlying(DoCommandFlag::AllTiles) == 8 && CMD_COMPANY_CTRL == 90 && CMD_END == 145 && std::is_same_v<CommandFlags::BaseType, uint16_t>);
static_assert(to_underlying(CommandFlag::Server) == 0 && to_underlying(CommandFlag::Spectator) == 1 && to_underlying(CommandFlag::NoTest) == 5 && to_underlying(CommandFlag::Deity) == 8 && to_underlying(CommandFlag::NoEst) == 10);
static_assert(to_underlying(CommandType::ServerSetting) == 7 && to_underlying(CommandType::End) == 9);
static_assert(to_underlying(CommandPauseLevel::NoActions) == 0 && to_underlying(CommandPauseLevel::NoConstruction) == 1 && to_underlying(CommandPauseLevel::NoLandscaping) == 2 && to_underlying(CommandPauseLevel::AllActions) == 3);
static_assert(AIR_HELICOPTER == 0 && AIR_AIRCRAFT == 2 && AIR_CTOL == 1 && HANGAR == 1);
static_assert(AIR_HELI == 0 && EC_DIESEL == 1 && EC_ELECTRIC == 2 && EC_MAGLEV == 4);
static_assert(RAILVEH_SINGLEHEAD == 0 && RAILVEH_MULTIHEAD == 1 && RAILVEH_WAGON == 2);
static_assert(RAILTYPE_LABEL_RAIL == 0x5241494c && RAILTYPE_LABEL_ELECTRIC == 0x454c524c && RAILTYPE_LABEL_MONO == 0x4d4f4e4f && RAILTYPE_LABEL_MAGLEV == 0x4d474c56);
static_assert(to_underlying(EngineMiscFlag::Uses2CC) == 1);
static_assert(OT_NOTHING == 0 && OT_GOTO_STATION == 1 && OT_GOTO_DEPOT == 2 && OT_LOADING == 3 && OT_LEAVESTATION == 4 && OT_DUMMY == 5 && OT_GOTO_WAYPOINT == 6 && OT_CONDITIONAL == 7 && OT_IMPLICIT == 8 && CO_SHARE == 0 && CO_COPY == 1 && CO_UNSHARE == 2);
static_assert(INVALID_VEH_ORDER_ID == 0xFF && to_underlying(OrderLoadType::NoLoad) == 4 && to_underlying(OrderUnloadType::Unload) == 1 && to_underlying(OrderUnloadType::Transfer) == 2 && to_underlying(OrderUnloadType::NoUnload) == 4);
static_assert(to_underlying(StationType::Truck) == 2 && to_underlying(StationType::Bus) == 3);
static_assert(to_underlying(StationType::Rail) == 0 && to_underlying(StationType::Airport) == 1 && to_underlying(StationType::Oilrig) == 4 && to_underlying(StationType::Dock) == 5);
static_assert(CARGO_NO_REFIT == 0xFE && static_cast<uint8_t>(OrderDepotTypeFlag::Service) == 0 && static_cast<uint8_t>(OrderNonStopFlag::NoIntermediate) == 0);
static_assert(CARGO_AUTO_REFIT == 0xFD && StationID::Invalid().base() == 0xFFFF);
static_assert(LinkGraph::MIN_TIMEOUT_DISTANCE == 32 && LinkGraph::STALE_LINK_DEPOT_TIMEOUT.base() == 1024 && LinkGraph::COMPRESSION_INTERVAL.base() == 256);
static_assert(EconomyTime::INVALID_DATE.base() == -1 && INVALID_NODE == UINT16_MAX && LinkGraphID::Invalid().base() == UINT16_MAX);
static_assert(EdgeUpdateModes{EdgeUpdateMode::Increase}.base() == 1 && EdgeUpdateModes{EdgeUpdateMode::Refresh}.base() == 2 && EdgeUpdateModes{EdgeUpdateMode::Restricted}.base() == 4 && EdgeUpdateModes{EdgeUpdateMode::Unrestricted}.base() == 8);
static_assert(VL_STANDARD == 0 && VL_SHARED_ORDERS == 1 && VL_STATION_LIST == 2 && VL_DEPOT_LIST == 3 && VL_GROUP_LIST == 4);
static_assert(GVSF_FRONT == 0 && GVSF_ARTICULATED_PART == 1 && GVSF_WAGON == 2 && GVSF_ENGINE == 3 && GVSF_FREE_WAGON == 4 && GVSF_MULTIHEADED == 5);
static_assert(CCF_ARRANGE.base() == 3);
static_assert(PR_BUILD_SIGNALS == 3 && PR_BUILD_DEPOT_TRAIN == 5 && PR_CLEAR_ROUGH == 23 && PR_CLEAR_SIGNALS == 28 && PR_CLEAR_DEPOT_TRAIN == 30 && PR_CLEAR_WATER == 34 && PR_TOWN_ACTION == 56 && PR_BUILD_FOUNDATION == 57);
static_assert(to_underlying(SourceType::Town) == 1 && to_underlying(SourceType::Headquarters) == 2);
static_assert(AT_OILRIG == 9 && OBJECT_STATUE == 2 && EXPENSES_CONSTRUCTION == 0 && EXPENSES_OTHER == 12 && COMPANY_SPECTATOR.base() == 0xFF && MP_INDUSTRY == 8 && MP_OBJECT == 10);
static_assert(RATING_MINIMUM == -1000 && RATING_MAXIMUM == 1000 && RATING_BRIBE_UP_STEP == 200 && RATING_BRIBE_MAXIMUM == 800 && RATING_BRIBE_DOWN_TO == -50);
static uint16_t Shared_town_index(uint32_t tile) noexcept { return GetTownIndex(TileIndex{tile}).base(); }
static uint8_t Shared_road_bits(uint32_t tile, uint8_t type, bool straight) noexcept { return GetAnyRoadBits(TileIndex{tile}, static_cast<RoadTramType>(type), straight); }
static uint32_t SharedMapMaxX() noexcept { return Map::MaxX(); }
static uint32_t SharedMapMaxY() noexcept { return Map::MaxY(); }
static bool SharedNoJetcrash() noexcept { return _cheats.no_jetcrash.value; }

static size_t SharedTownCount() noexcept { return Town::GetNumItems(); }
static bool SharedRecession() noexcept { return EconomyIsInRecession(); }
static void SharedForEachStation(void *context, void (*visit)(void *, const OpenTTDStation *, OpenTTDStationService *, uint16_t)) noexcept
{
	for (Station *st : Station::Iterate()) {
		visit(context, RustStation(st), RustStationServiceOwner(st), RustBaseStationID(st));
	}
}

/** Stateless STL permutation primitive; storage and tree control flow belong to Rust. */
static size_t RustKdtreePartition(OpenTTDKdtreeKey *keys, size_t count) noexcept
{
	auto *end = keys + count;
	auto *mid = keys + count / 2;
	std::nth_element(keys, mid, end, [](const OpenTTDKdtreeKey &a, const OpenTTDKdtreeKey &b) { return a.coordinate < b.coordinate; });
	auto split = mid->coordinate;
	return std::partition(keys, end, [=](const OpenTTDKdtreeKey &k) { return k.coordinate < split; }) - keys;
}

/** `FatalError` of a message Rust formatted. */
static void RustFatalError(const uint8_t *message, size_t size) noexcept { FatalErrorI(std::string(reinterpret_cast<const char *>(message), size)); }

/** `std::get` of an alternative the variant does not hold, which throws `std::bad_variant_access` with the standard library's own reason. Nothing catches it, so the game terminates. */
static void RustBadVariantAccess() noexcept
{
	std::variant<std::monostate, int> variant;
	static_cast<void>(std::get<int>(variant));
}

/** `&st->had_vehicle_of_type` of a resolved station, as its base byte's address. */
static uint8_t *StationHadVehicleOfTypeField(Station *st) noexcept { return reinterpret_cast<uint8_t *>(&st->had_vehicle_of_type); }

/** The leaves of the translation table `Member` of a GRFFile, a `std::vector` of labels. */
template <auto Member>
static constexpr OpenTTDTranslationServices RustTranslationTable()
{
	using Table = std::remove_reference_t<decltype(std::declval<GRFFile &>().*Member)>;
	return {
		.gettable = [](GRFFile *file) noexcept { return reinterpret_cast<OpenTTDTranslationTable *>(&(file->*Member)); },
		.clear = [](OpenTTDTranslationTable *table) noexcept { reinterpret_cast<Table *>(table)->clear(); },
		.reserve = [](OpenTTDTranslationTable *table, uint32_t last) noexcept { reinterpret_cast<Table *>(table)->reserve(last); },
		.push_back = [](OpenTTDTranslationTable *table, uint32_t label) noexcept { reinterpret_cast<Table *>(table)->push_back(typename Table::value_type(label)); },
		.assign = [](OpenTTDTranslationTable *table, const OpenTTDTranslationTable *source) noexcept { *reinterpret_cast<Table *>(table) = *reinterpret_cast<const Table *>(source); },
	};
}
static constexpr OpenTTDTranslationTables _rust_translation_tables{
	.cargo_list = RustTranslationTable<&GRFFile::cargo_list>(),
	.railtype_list = RustTranslationTable<&GRFFile::railtype_list>(),
	.roadtype_list = RustTranslationTable<&GRFFile::roadtype_list>(),
	.tramtype_list = RustTranslationTable<&GRFFile::tramtype_list>(),
};

/* Action 3's handlers pass these bounds and keys to the slots below as integers. */
static_assert(CF_END == 9 && RTSG_END == 13 && ROTSG_END == 12 && GSF_DEFAULT == 22);
static_assert(GSF_ORIGINAL_STRINGS == 0x48 && static_cast<uint8_t>(StandardSpriteGroup::Default) == 0 && static_cast<uint8_t>(StandardSpriteGroup::Purchase) == 1);
constinit const OpenTTDSharedServices _rust_shared_services{
	/* The entry's context and random draw. */
	.context = nullptr,
	.random = SharedRandom,
	/* Tables of other owners. */
	.command_post = GetRustCommandPostServices,
	.company_identity = []() noexcept { return &GetRustCompanyIdentityServices(); },
	.map = &_rust_map_statics,
	.movement = &_rust_movement_services,
	.newgrf_specs = &_rust_newgrf_specs,
	.pbs_services = [](const OpenTTDSharedServices *) noexcept { return &GetPbsServices(); },
	.road_commands = []() noexcept { return &GetRustRoadCommandServices(); },
	.road_stops = []() noexcept { return &GetRustRoadStopServices(); },
	.settings = &_rust_setting_addresses,
	.snow_line_support = { .create = CreateSnowLine, .destroy = DestroySnowLine },
	.station_catchment = []() noexcept { return &GetRustStationCatchmentServices(); },
	.station_commands = []() noexcept { return &GetRustStationCommandServices(); },
	.translation_tables = &_rust_translation_tables,
	.type_availability = []() noexcept { return &GetRustTypeAvailabilityServices(); },
	.water_services = []() noexcept { return &GetRustWaterGroundServices(); },
	/* Companies. */
	.company_human = OpenTTDCompanyIsValidHuman,
	.company_valid = OpenTTDCompanyIsValid,
	.current_company = RustCurrentCompanyID,
	.local_company = RustLocalCompanyID,
	.next_company = SharedNextCompany,
	.set_local_company_id = [](uint8_t company) noexcept { _local_company = CompanyID(company); },
	/* Game state and settings, read as values. */
	.autoslope = RustAutoslopeEnabled,
	.build_on_slopes = RustBuildOnSlopes,
	.cargo_name = RustCargoName,
	.disaster_sound = RustDisasterSound,
	.forbid_90_deg = RustForbid90Deg,
	.no_jetcrash = SharedNoJetcrash,
	.plane_crashes = RustPlaneCrashes,
	.plane_speed = RustPlaneSpeed,
	.recession = SharedRecession,
	.service_at_helipad = RustServiceAtHelipad,
	.station_serve_neutral = RustServeNeutralIndustries,
	.tick_counter = openttd_orders_tick_counter,
	/* Map reads and writes. */
	.apply_foundation = RustApplyFoundation,
	.bridge_speed = MapSvcBridgeSpeed,
	.clear_bridge_middle = RustClearBridgeMiddle,
	.depot_index = MapSvcDepotIndex,
	.industry_gfx = [](uint32_t tile) noexcept -> uint16_t { return GetIndustryGfx(TileIndex(tile)); },
	.make_shore = OpenTTDMakeShore,
	.make_snow = RustMakeSnow,
	.map_max_x = SharedMapMaxX,
	.map_max_y = SharedMapMaxY,
	.set_fence = RustSetFieldFence,
	.set_tile_owner = RustSetTileOwner,
	.set_tropic_zone = SharedSetTropicZone,
	.tile_max_z = Shared_tile_max_z,
	.tile_slope = SharedTileSlope,
	.tile_valid = Shared_tile_valid,
	.tile_z = SharedTileZ,
	.town_index = Shared_town_index,
	/* Rail types. */
	.rail_type_acceleration_type = [](const RailTypeInfo *rti) noexcept { return to_underlying(rti->acceleration_type); },
	.rail_type_badges = [](const RailTypeInfo *rti) noexcept { return RustSpecBadgeView(rti); },
	.rail_type_compatible_railtypes = [](const RailTypeInfo *rti) noexcept { return rti->compatible_railtypes.base(); },
	.rail_type_cost_multiplier = [](const RailTypeInfo *rti) noexcept { return rti->cost_multiplier; },
	.rail_type_curve_speed = [](const RailTypeInfo *rti) noexcept { return rti->curve_speed; },
	.rail_type_flags = [](const RailTypeInfo *rti) noexcept { return rti->flags.base(); },
	.rail_type_info = [](RailType rt) noexcept { return GetRailTypeInfo(rt); },
	.rail_type_introduces_railtypes = [](const RailTypeInfo *rti) noexcept { return rti->introduces_railtypes.base(); },
	.rail_type_introduction_date = [](const RailTypeInfo *rti) noexcept { return rti->introduction_date.base(); },
	.rail_type_introduction_required_railtypes = [](const RailTypeInfo *rti) noexcept { return rti->introduction_required_railtypes.base(); },
	.rail_type_label = [](const RailTypeInfo *rti) noexcept { return rti->label; },
	.rail_type_maintenance_multiplier = [](const RailTypeInfo *rti) noexcept { return rti->maintenance_multiplier; },
	.rail_type_max_speed = [](const RailTypeInfo *rti) noexcept { return rti->max_speed; },
	.rail_type_powered_railtypes = [](const RailTypeInfo *rti) noexcept { return rti->powered_railtypes.base(); },
	/* Road. */
	.road_bits = Shared_road_bits,
	.road_powered = Shared_road_powered,
	.set_crossing_reserved = RustSetCrossingReserved,
	.set_road_bits = Shared_set_road_bits,
	.set_road_directions = Shared_set_road_directions,
	.set_road_owner = RustSetRoadOwner,
	.set_road_type = Shared_set_road_type,
	/* Stations and waypoints. */
	.base_station = [](uint16_t station) noexcept { return BaseStation::Get(StationID(station)); },
	.for_each_station = SharedForEachStation,
	.station_had_vehicle_of_type_field = StationHadVehicleOfTypeField,
	.waypoint_is_single_tile = RustWaypointSingleTile,
	/* Towns. */
	.house_spec_get = RustHouseSpec,
	.town_by_id = [](uint32_t id) noexcept { return reinterpret_cast<OpenTTDTownHandle *>(OpenTTDTownShellByID(id)); },
	.town_count = SharedTownCount,
	.town_next_id = OpenTTDNextTownID,
	.town_owner = SharedTownOwner,
	.town_owner_by_id = OpenTTDTownOwnerByID,
	/* Vehicles. */
	.vehicle_next = RustNextVehicle,
	/* NewGRF files and callbacks. */
	.allocate_sound = [](uint32_t num) noexcept { return AllocateSound(num); },
	.badge_list_assign = [](std::vector<BadgeID> *badges, const BadgeID *ids, size_t count) noexcept { *badges = std::vector<BadgeID>(ids, ids + count); },
	.badge_set_flags = [](Badge *badge, uint32_t flags) noexcept { badge->flags = static_cast<BadgeFlags>(flags); },
	.badge_set_grf_file = [](Badge *badge, const GRFFile *grffile) noexcept { badge->grf_prop.SetGRFFile(grffile); },
	.badge_set_local_id = [](Badge *badge, uint16_t local_id) noexcept { badge->grf_prop.local_id = local_id; },
	.badge_set_name = [](Badge *badge, StringID name) noexcept { badge->name = name; },
	.badge_set_sprite_group = [](Badge *badge, uint8_t feature, const SpriteGroup *group) noexcept { badge->grf_prop.SetSpriteGroup(static_cast<GrfSpecFeature>(feature), group); },
	.bridge_spec_ctrl_flags = [](const BridgeSpec *bridge) noexcept { return bridge->ctrl_flags.base(); },
	.bridge_spec_get = [](uint32_t id) noexcept { return &_bridge[id]; },
	.bridge_spec_material = [](BridgeSpec *bridge) noexcept { return &bridge->material; },
	.bridge_spec_set_avail_year = [](BridgeSpec *bridge, int32_t avail_year) noexcept { bridge->avail_year = TimerGameCalendar::Year{avail_year}; },
	.bridge_spec_set_ctrl_flags = [](BridgeSpec *bridge, uint8_t ctrl_flags) noexcept { bridge->ctrl_flags = BridgeSpec::ControlFlags{ctrl_flags}; },
	.bridge_spec_set_flags = [](BridgeSpec *bridge, uint8_t flags) noexcept { bridge->flags = flags; },
	.bridge_spec_set_max_length = [](BridgeSpec *bridge, uint16_t max_length) noexcept { bridge->max_length = max_length; },
	.bridge_spec_set_min_length = [](BridgeSpec *bridge, uint8_t min_length) noexcept { bridge->min_length = min_length; },
	.bridge_spec_set_pillar_flags = [](BridgeSpec *bridge, size_t piece, Axis axis, uint8_t flags) noexcept { bridge->pillar_flags[piece][axis] = BridgePillarFlags{flags}; },
	.bridge_spec_set_price = [](BridgeSpec *bridge, uint16_t price) noexcept { bridge->price = price; },
	.bridge_spec_set_speed = [](BridgeSpec *bridge, uint16_t speed) noexcept { bridge->speed = speed; },
	.bridge_spec_sprite_table_empty = [](const BridgeSpec *bridge, size_t piece) noexcept { return bridge->sprite_table[piece].empty(); },
	.bridge_spec_sprite_table_entry = [](BridgeSpec *bridge, size_t piece, size_t sprite) noexcept { return &bridge->sprite_table[piece][sprite]; },
	.bridge_spec_sprite_table_piece_resize = [](BridgeSpec *bridge, size_t piece, size_t size) noexcept { bridge->sprite_table[piece].resize(size); },
	.bridge_spec_sprite_table_resize = [](BridgeSpec *bridge, size_t size) noexcept { bridge->sprite_table.resize(size); },
	.bridge_spec_sprite_table_size = [](const BridgeSpec *bridge) noexcept { return bridge->sprite_table.size(); },
	.bridge_spec_transport_name = [](BridgeSpec *bridge, size_t index) noexcept { return &bridge->transport_name[index]; },
	.copyable_badges = RustCopyableBadges,
	.currency_spec_code_clear = [](size_t index) noexcept { _currency_specs[index].code.clear(); },
	.currency_spec_set_name = [](size_t index, StringID name) noexcept { _currency_specs[index].name = name; },
	.currency_spec_set_prefix = [](size_t index, const uint8_t *data, size_t size) noexcept { _currency_specs[index].prefix.assign(reinterpret_cast<const char *>(data), size); },
	.currency_spec_set_rate = [](size_t index, uint16_t rate) noexcept { _currency_specs[index].rate = rate; },
	.currency_spec_set_separator = [](size_t index, const uint8_t *data, size_t size) noexcept { _currency_specs[index].separator.assign(reinterpret_cast<const char *>(data), size); },
	.currency_spec_set_suffix = [](size_t index, const uint8_t *data, size_t size) noexcept { _currency_specs[index].suffix.assign(reinterpret_cast<const char *>(data), size); },
	.currency_spec_set_symbol_pos = [](size_t index, uint8_t symbol_pos) noexcept { _currency_specs[index].symbol_pos = symbol_pos; },
	.currency_spec_set_to_euro = [](size_t index, int32_t to_euro) noexcept { _currency_specs[index].to_euro = TimerGameCalendar::Year{to_euro}; },
	.error_unknown_callback_result = RustUnknownCallbackResult,
	.get_badge = [](uint32_t index) noexcept { return GetBadge(BadgeID{index}); },
	.get_badge_variable_result = [](const GRFFile *grffile, const BadgeID *badges, size_t count, uint32_t parameter) noexcept { return GetBadgeVariableResult(*grffile, std::span{badges, count}, parameter); },
	.get_company_info = RustCompanyInfo,
	.get_error_message_from_location_callback_result = [](OpenTTDCommandCost *out, uint16_t cb_res, const int32_t *textstack, size_t textstack_len, const GRFFile *grffile, StringID default_error) noexcept { *reinterpret_cast<CommandCost *>(out) = GetErrorMessageFromLocationCallbackResult(cb_res, {textstack, textstack_len}, grffile, default_error); },
	.get_language = [](uint8_t newgrflangid) noexcept { return GetLanguage(newgrflangid); },
	.get_num_sounds = []() noexcept { return GetNumSounds(); },
	.get_or_create_badge = [](const uint8_t *data, size_t size) noexcept { return GetOrCreateBadge({reinterpret_cast<const char *>(data), size}).index.base(); },
	.get_sound = [](uint16_t sound_id) noexcept { return GetSound(sound_id); },
	.grf_boolean_callback = OpenTTDConvertBooleanCallback,
	.grf_cargo_map = RustGRFCargoMap,
	.grf_file_airportspec_clear = [](GRFFile *file) noexcept { file->airportspec.clear(); },
	.grf_file_airportspec_get = [](const GRFFile *file, size_t id) noexcept { return file->airportspec[id].get(); },
	.grf_file_airportspec_make_unique = [](GRFFile *file, size_t id, const AirportSpec *source) noexcept { file->airportspec[id] = std::make_unique<AirportSpec>(*source); return file->airportspec[id].get(); },
	.grf_file_airportspec_resize = [](GRFFile *file, size_t size) noexcept { file->airportspec.resize(size); },
	.grf_file_airportspec_shrink_to_fit = [](GRFFile *file) noexcept { file->airportspec.shrink_to_fit(); },
	.grf_file_airportspec_size = [](const GRFFile *file) noexcept { return file->airportspec.size(); },
	.grf_file_airtspec_clear = [](GRFFile *file) noexcept { file->airtspec.clear(); },
	.grf_file_airtspec_get = [](const GRFFile *file, size_t id) noexcept { return file->airtspec[id].get(); },
	.grf_file_airtspec_make_unique = [](GRFFile *file, size_t id, const AirportTileSpec *source) noexcept { file->airtspec[id] = std::make_unique<AirportTileSpec>(*source); return file->airtspec[id].get(); },
	.grf_file_airtspec_resize = [](GRFFile *file, size_t size) noexcept { file->airtspec.resize(size); },
	.grf_file_airtspec_shrink_to_fit = [](GRFFile *file) noexcept { file->airtspec.shrink_to_fit(); },
	.grf_file_airtspec_size = [](const GRFFile *file) noexcept { return file->airtspec.size(); },
	.grf_file_at_or_null = RustGRFFileAtOrNull,
	.grf_file_badge_list = [](const GRFFile *file, size_t index) noexcept -> uint32_t { return file->badge_list[index].base(); },
	.grf_file_badge_list_clear = [](GRFFile *file) noexcept { file->badge_list.clear(); },
	.grf_file_badge_list_push_back = [](GRFFile *file, uint32_t index) noexcept { file->badge_list.push_back(BadgeID{index}); },
	.grf_file_badge_list_reserve = [](GRFFile *file, size_t size) noexcept { file->badge_list.reserve(size); },
	.grf_file_badge_list_size = [](const GRFFile *file) noexcept { return std::size(file->badge_list); },
	.grf_file_badge_map_find = [](const GRFFile *file, uint16_t id, uint32_t *badge) noexcept { auto found = file->badge_map.find(id); if (found == std::end(file->badge_map)) return false; *badge = found->second.base(); return true; },
	.grf_file_cargo_list = [](const GRFFile *file) noexcept -> OpenTTDCargoLabels { return {reinterpret_cast<const uint32_t *>(file->cargo_list.data()), file->cargo_list.size()}; },
	.grf_file_cargo_list_assign = [](GRFFile *file, OpenTTDCargoLabels labels) noexcept { auto data = reinterpret_cast<const CargoLabel *>(labels.data); file->cargo_list.assign(data, data + labels.size); },
	.grf_file_cargo_list_is_fallback = [](const GRFFile *file) noexcept { return file->cargo_list_is_fallback; },
	.grf_file_cargo_list_resize = [](GRFFile *file, size_t size, uint32_t label) noexcept { file->cargo_list.resize(size, CargoLabel{label}); },
	.grf_file_cargo_map_fill = [](GRFFile *file, uint8_t value) noexcept { file->cargo_map.fill(value); },
	.grf_file_grf_features_set = [](GRFFile *file, GrfSpecFeature feature) noexcept { file->grf_features.Set(feature); },
	.grf_file_housespec_clear = [](GRFFile *file) noexcept { file->housespec.clear(); },
	.grf_file_housespec_get = [](const GRFFile *file, size_t id) noexcept { return file->housespec[id].get(); },
	.grf_file_housespec_make_unique = [](GRFFile *file, size_t id, const HouseSpec *source) noexcept { file->housespec[id] = std::make_unique<HouseSpec>(*source); return file->housespec[id].get(); },
	.grf_file_housespec_resize = [](GRFFile *file, size_t size) noexcept { file->housespec.resize(size); },
	.grf_file_housespec_shrink_to_fit = [](GRFFile *file) noexcept { file->housespec.shrink_to_fit(); },
	.grf_file_housespec_size = [](const GRFFile *file) noexcept { return file->housespec.size(); },
	.grf_file_id = RustGRFFileID,
	.grf_file_language_map_case_map_push_back = [](GRFFile *file, uint8_t langid, uint8_t newgrf_id, uint8_t openttd_id) noexcept { file->language_map[langid].case_map.push_back({newgrf_id, openttd_id}); },
	.grf_file_language_map_gender_map_push_back = [](GRFFile *file, uint8_t langid, uint8_t newgrf_id, uint8_t openttd_id) noexcept { file->language_map[langid].gender_map.push_back({newgrf_id, openttd_id}); },
	.grf_file_language_map_set_plural_form = [](GRFFile *file, uint8_t langid, int32_t plural_form) noexcept { file->language_map[langid].plural_form = plural_form; },
	.grf_file_name = RustGRFFileName,
	.grf_file_num_sounds = [](const GRFFile *file) noexcept { return file->num_sounds; },
	.grf_file_objectspec_get = [](const GRFFile *file, size_t id) noexcept { return file->objectspec[id].get(); },
	.grf_file_objectspec_make_unique = [](GRFFile *file, size_t id) noexcept { return (file->objectspec[id] = std::make_unique<ObjectSpec>()).get(); },
	.grf_file_objectspec_resize = [](GRFFile *file, size_t size) noexcept { file->objectspec.resize(size); },
	.grf_file_objectspec_size = [](const GRFFile *file) noexcept { return file->objectspec.size(); },
	.grf_file_param_resize = [](GRFFile *file, size_t size) noexcept { file->param.resize(size); },
	.grf_file_param_size = [](const GRFFile *file) noexcept { return file->param.size(); },
	.grf_file_railtype_list = [](const GRFFile *file) noexcept { return OpenTTDRailTypeLabels{.data = file->railtype_list.data(), .size = file->railtype_list.size()}; },
	.grf_file_railtype_map = [](GRFFile *file) noexcept { return OpenTTDRailTypeMap{.data = file->railtype_map.data(), .size = std::size(file->railtype_map)}; },
	.grf_file_roadstops_get = [](const GRFFile *file, size_t id) noexcept { return file->roadstops[id].get(); },
	.grf_file_roadstops_make_unique = [](GRFFile *file, size_t id) noexcept { file->roadstops[id] = std::make_unique<RoadStopSpec>(); return file->roadstops[id].get(); },
	.grf_file_roadstops_resize = [](GRFFile *file, size_t size) noexcept { file->roadstops.resize(size); },
	.grf_file_roadstops_size = [](const GRFFile *file) noexcept { return file->roadstops.size(); },
	.grf_file_roadtype_list = [](const GRFFile *file) noexcept { return OpenTTDRoadTypeLabels{.data = file->roadtype_list.data(), .size = file->roadtype_list.size()}; },
	.grf_file_roadtype_map = [](GRFFile *file) noexcept { return OpenTTDRoadTypeMap{.data = file->roadtype_map.data(), .size = std::size(file->roadtype_map)}; },
	.grf_file_set_badge_map = [](GRFFile *file, uint16_t id, uint32_t index) noexcept { file->badge_map[id] = BadgeID{index}; },
	.grf_file_set_canal_local_properties_callback_mask = [](GRFFile *file, size_t id, uint8_t callback_mask) noexcept { file->canal_local_properties[id].callback_mask = static_cast<CanalCallbackMasks>(callback_mask); },
	.grf_file_set_canal_local_properties_flags = [](GRFFile *file, size_t id, uint8_t flags) noexcept { file->canal_local_properties[id].flags = flags; },
	.grf_file_set_cargo_list = [](GRFFile *file, uint32_t id, uint32_t label) noexcept { file->cargo_list[id] = CargoLabel{label}; },
	.grf_file_set_cargo_list_is_fallback = [](GRFFile *file, bool cargo_list_is_fallback) noexcept { file->cargo_list_is_fallback = cargo_list_is_fallback; },
	.grf_file_set_cargo_map = [](GRFFile *file, uint8_t cargo, uint8_t value) noexcept { file->cargo_map[cargo] = value; },
	.grf_file_set_grf_version = [](GRFFile *file, uint8_t grf_version) noexcept { file->grf_version = grf_version; },
	.grf_file_set_grfid = [](GRFFile *file, uint32_t grfid) noexcept { file->grfid = grfid; },
	.grf_file_set_num_sounds = [](GRFFile *file, uint16_t num_sounds) noexcept { file->num_sounds = num_sounds; },
	.grf_file_set_param = [](GRFFile *file, size_t index, uint32_t value) noexcept { file->param[index] = value; },
	.grf_file_set_price_base_multipliers = [](GRFFile *file, size_t id, int8_t multiplier) noexcept { file->price_base_multipliers[id] = multiplier; },
	.grf_file_set_sound_offset = [](GRFFile *file, uint32_t sound_offset) noexcept { file->sound_offset = sound_offset; },
	.grf_file_set_traininfo_vehicle_pitch = [](GRFFile *file, int32_t traininfo_vehicle_pitch) noexcept { file->traininfo_vehicle_pitch = traininfo_vehicle_pitch; },
	.grf_file_set_traininfo_vehicle_width = [](GRFFile *file, uint32_t traininfo_vehicle_width) noexcept { file->traininfo_vehicle_width = traininfo_vehicle_width; },
	.grf_file_sound_offset = [](const GRFFile *file) noexcept -> uint32_t { return file->sound_offset; },
	.grf_file_stations_get = [](const GRFFile *file, size_t id) noexcept { return file->stations[id].get(); },
	.grf_file_stations_make_unique = [](GRFFile *file, size_t id) noexcept { file->stations[id] = std::make_unique<StationSpec>(); return file->stations[id].get(); },
	.grf_file_stations_resize = [](GRFFile *file, size_t size) noexcept { file->stations.resize(size); },
	.grf_file_stations_size = [](const GRFFile *file) noexcept { return file->stations.size(); },
	.grf_file_traininfo_vehicle_pitch = RustGRFTrainPitch,
	.grf_file_traininfo_vehicle_width = RustGRFTrainWidth,
	.grf_file_tramtype_list = [](const GRFFile *file) noexcept { return OpenTTDRoadTypeLabels{.data = file->tramtype_list.data(), .size = file->tramtype_list.size()}; },
	.grf_file_tramtype_map = [](GRFFile *file) noexcept { return OpenTTDRoadTypeMap{.data = file->tramtype_map.data(), .size = std::size(file->tramtype_map)}; },
	.grf_file_version = RustGRFFileVersion,
	.grf_parameter = RustGRFParameter,
	.grf_price_shift = RustGRFPriceShift,
	.house_spec_building_name = [](HouseSpec *spec) noexcept { return &spec->building_name; },
	.language_metadata_get_case_index = [](const LanguageMetadata *lang, const uint8_t *data, size_t size) noexcept { return lang->GetCaseIndex({reinterpret_cast<const char *>(data), size}); },
	.language_metadata_get_gender_index = [](const LanguageMetadata *lang, const uint8_t *data, size_t size) noexcept { return lang->GetGenderIndex({reinterpret_cast<const char *>(data), size}); },
	.mark_badge_seen = [](uint32_t index, uint8_t feature) noexcept { MarkBadgeSeen(BadgeID{index}, static_cast<GrfSpecFeature>(feature)); },
	.nearby_tile_information = RustNearbyTileInformation,
	.object_spec_set_callback_mask = [](ObjectSpec *spec, uint16_t callback_mask) noexcept { spec->callback_mask = static_cast<ObjectCallbackMasks>(callback_mask); },
	.object_spec_set_class_index = [](ObjectSpec *spec, uint16_t class_index) noexcept { spec->class_index = static_cast<ObjectClassID>(class_index); },
	.sound_entry_assign = [](SoundEntry *base, size_t index, const SoundEntry *source) noexcept { base[index] = *source; },
	.sound_entry_set_file = [](SoundEntry *base, size_t index, SpriteFile *file) noexcept { base[index].file = file; },
	.sound_entry_set_file_offset = [](SoundEntry *base, size_t index, size_t file_offset) noexcept { base[index].file_offset = file_offset; },
	.sound_entry_set_grf_container_ver = [](SoundEntry *base, size_t index, uint8_t grf_container_ver) noexcept { base[index].grf_container_ver = grf_container_ver; },
	.sound_entry_set_priority = [](SoundEntry *base, size_t index, uint8_t priority) noexcept { base[index].priority = priority; },
	.sound_entry_set_source = [](SoundEntry *base, size_t index, SoundSource source) noexcept { base[index].source = source; },
	.sound_entry_set_volume = [](SoundEntry *base, size_t index, uint8_t volume) noexcept { base[index].volume = volume; },
	.sprite_groups = []() noexcept { return &GetRustSpriteGroupServices(); },
	.terrain_type = RustTerrainType,
	.water_feature = [](uint8_t feature) noexcept { return &_water_feature[feature]; },
	.water_feature_set_grffile = [](WaterFeature *wf, const GRFFile *grffile) noexcept { wf->grffile = grffile; },
	.water_feature_set_group = [](WaterFeature *wf, const SpriteGroup *group) noexcept { wf->group = group; },
	/* Native library operations. */
	.kdtree_partition = RustKdtreePartition,
	.network_client_info = [](uint32_t id) noexcept { return NetworkClientInfo::GetByClientID(ClientID(id)); },
	.string_data = [](const void *ptr, size_t *length) noexcept {
		const std::string &str = *static_cast<const std::string *>(ptr);
		*length = str.size();
		return reinterpret_cast<const uint8_t *>(str.data());
	},
	.utf8_length = RustUtf8Length,
	/* Presentation: sound, dirty marks and cost animation. */
	.cost_animation = RustCostOrIncomeAnimation,
	.mark_dirty = RustMarkTileDirty,
	.mark_dirty_height = RustMarkTileDirtyHeight,
	.play_sound = RustPlayTileSound,
	.play_tile_sound = RustGRFPlayTileSound,
	.screen_dirty = RustScreenDirty,
	/* Fatal and diagnostic paths. */
	.bad_variant_access = RustBadVariantAccess,
	.fatal_error = RustFatalError,
	.not_reached = RustNotReached,
	.yapf_rail_dump_state = YapfRailDumpState,
};

/* Rust's native_assert! follows this game's assert policy at build time (cargo feature native-assert). */
#if (!defined(NDEBUG) || defined(WITH_ASSERT)) != defined(OPENTTD_RUST_NATIVE_ASSERT)
#	error "The Rust archive's native-assert feature must match this game's assert policy"
#endif

/* Game entries also bind the canonical fatal slot; tool-only links keep assertion binding. */
[[maybe_unused]] static const bool _rust_invariants_bound = (openttd_rust_assert_bind(RustAssertFailed, &_rust_shared_services), true);

const OpenTTDSharedServices &GetRustSharedServices() noexcept
{
	return _rust_shared_services;
}
static OpenTTDRandomSeeds SharedSaveRandomSeeds() noexcept
{
	SavedRandomSeeds seeds;
	SaveRandomSeeds(&seeds);
	return {.random = {seeds.random.state[0], seeds.random.state[1]}, .interactive = {seeds.interactive_random.state[0], seeds.interactive_random.state[1]}};
}
static void SharedRestoreRandomSeeds(OpenTTDRandomSeeds seeds) noexcept
{
	RestoreRandomSeeds({{seeds.random[0], seeds.random[1]}, {seeds.interactive[0], seeds.interactive[1]}});
}
static void SharedSetRandomSeed(uint32_t seed) noexcept { SetRandomSeed(seed); }
const OpenTTDRandomServices &GetRustRandomServices() noexcept
{
	static const OpenTTDRandomServices services{.restore = SharedRestoreRandomSeeds, .save = SharedSaveRandomSeeds, .set_seed = SharedSetRandomSeed};
	return services;
}

const OpenTTDRailMapServices &GetRustRailMapServices() noexcept
{
	static const OpenTTDRailMapServices services{
		.cycle_signal_side = RustCycleSignalSide,
		.depot_reserved = RustDepotReserved,
		.ground = &GetRustRailGroundServices(),
		.make_rail_depot = RustMakeRailDepot,
		.make_rail_normal = RustMakeRailNormal,
		.rail_reservation = RustRailReservation,
		.set_depot_exit = RustSetDepotExit,
		.set_has_signals = RustSetHasSignals,
		.set_present_signals = RustSetPresentSignals,
		.set_rail_type = RustSetRailType,
		.set_signal_state = RustRailSetSignalState,
		.set_signal_states = RustSetSignalStates,
		.set_signal_type = RustSetSignalType,
		.set_signal_variant = RustSetSignalVariant,
		.set_track_bits = RustSetTrackBits,
		.set_track_reservation = RustSetTrackReservation,
		.signal_variant = RustSignalVariant,
	};
	return services;
}

#include "service_table_check.hpp"
#include "abi-visit-OpenTTDRandomServices.hpp"
#include "abi-visit-OpenTTDRailMapServices.hpp"
#include "abi-visit-OpenTTDCommandServices.hpp"
#include "abi-visit-OpenTTDCommandCostServices.hpp"
#include "abi-visit-OpenTTDSharedServices.hpp"
#include "abi-visit-OpenTTDSnowLineSupport.hpp"
#include "abi-visit-OpenTTDTranslationServices.hpp"
#include "abi-visit-OpenTTDPbsServices.hpp"
#include "abi-visit-OpenTTDLiveGraphServices.hpp"
#include "abi-visit-OpenTTDEnvironmentServices.hpp"
#include "abi-visit-OpenTTDWaterRestorationServices.hpp"
#include "abi-visit-OpenTTDAirportSpecServices.hpp"
#include "abi-visit-OpenTTDAirportTileSpecServices.hpp"
#include "abi-visit-OpenTTDHouseSpecServices.hpp"
#include "abi-visit-OpenTTDObjectSpecServices.hpp"
#include "abi-visit-OpenTTDRoadStopSpecServices.hpp"
#include "abi-visit-OpenTTDStationSpecServices.hpp"
#include "abi-visit-OpenTTDAirportTileSpecAnimated.hpp"
#include "abi-visit-OpenTTDHouseSpecAnimated.hpp"
#include "abi-visit-OpenTTDObjectSpecAnimated.hpp"
#include "abi-visit-OpenTTDObjectSpecAnimation.hpp"
#include "abi-visit-OpenTTDRoadStopSpecAnimated.hpp"
#include "abi-visit-OpenTTDStationSpecAnimated.hpp"
#include "abi-visit-OpenTTDAirportTileSpecAnimation.hpp"
#include "abi-visit-OpenTTDRoadStopSpecAnimation.hpp"
#include "abi-visit-OpenTTDStationSpecAnimation.hpp"
#include "abi-visit-OpenTTDAirportSpecStandard.hpp"
#include "abi-visit-OpenTTDAirportTileSpecStandard.hpp"
#include "abi-visit-OpenTTDHouseSpecStandard.hpp"
#include "abi-visit-OpenTTDObjectSpecStandard.hpp"
#include "abi-visit-OpenTTDAirportSpecSubstitute.hpp"
#include "abi-visit-OpenTTDAirportTileSpecSubstitute.hpp"
#include "abi-visit-OpenTTDHouseSpecSubstitute.hpp"
/* Each capability table Rust reaches is present and complete. */
static bool NewGRFSpecsComplete()
{
	const OpenTTDNewGRFSpecs &s = _rust_newgrf_specs;
	auto complete = [](const auto *table) { return table != nullptr && AbiServicesComplete(*table); };
	return complete(s.airport) && complete(s.airport->standard) && complete(s.airport->substitute) &&
		complete(s.airport_tile) && complete(s.airport_tile->animated) && complete(s.airport_tile->animation) && complete(s.airport_tile->standard) && complete(s.airport_tile->substitute) &&
		complete(s.house) && complete(s.house->animated) && complete(s.house->standard) && complete(s.house->substitute) &&
		complete(s.object) && complete(s.object->animated) && complete(s.object->animation) && complete(s.object->standard) &&
		complete(s.road_stop) && complete(s.road_stop->animated) && complete(s.road_stop->animation) &&
		complete(s.station) && complete(s.station->animated) && complete(s.station->animation);
}
bool CheckAbi_services()
{
	return AbiServicesComplete(GetPbsServices()) && AbiServicesComplete(GetRustLiveGraphServices()) &&
		AbiServicesComplete(GetRustEnvironmentServices()) &&
		AbiServicesComplete(GetRustRandomServices()) &&
		AbiServicesComplete(GetRustRailMapServices()) &&
		AbiServicesComplete(GetRustCommandServices()) &&
		AbiServicesComplete(GetRustCommandCostServices()) &&
		AbiServicesComplete(GetRustSharedServices()) &&
		AbiServicesComplete(GetRustSharedServices().snow_line_support) &&
		AbiServicesComplete(_rust_translation_tables.cargo_list) && AbiServicesComplete(_rust_translation_tables.railtype_list) &&
		AbiServicesComplete(_rust_translation_tables.roadtype_list) && AbiServicesComplete(_rust_translation_tables.tramtype_list) &&
		AbiServicesComplete(GetRustWaterRestorationServices()) &&
		GetRustSharedServices().newgrf_specs == &_rust_newgrf_specs && NewGRFSpecsComplete();
}

static void LiveGraphDelete(OpenTTDLiveGraph *graph) noexcept { delete graph->shell; }

const OpenTTDLiveGraphServices &GetRustLiveGraphServices() noexcept
{
	static const OpenTTDLiveGraphServices services{
		.pool = &_link_graph_pool.descriptor,
		.station_id = RustBaseStationID<const BaseStation>,
		.index = RustLinkGraphIndex,
		.delete_graph = LiveGraphDelete,
		.graph_id = RustStationLinkGraphIndex,
		.node = RustStationLinkGraphNode,
		.set_link_graph = RustStationSetLinkGraph,
		.set_node = RustStationSetLinkGraphNode,
		.available = RustLinkGraphAvailable,
		.allocate = RustLinkGraphAllocate,
		.shared = &GetRustSharedServices(),
	};
	return services;
}

static_assert(EV_CHIMNEY_SMOKE == 0);
static_assert(EV_STEAM_SMOKE == 1);
static_assert(EV_DIESEL_SMOKE == 2);
static_assert(EV_ELECTRIC_SPARK == 3);
static_assert(EV_CRASH_SMOKE == 4);
static_assert(EV_EXPLOSION_LARGE == 5);
static_assert(EV_BREAKDOWN_SMOKE == 6);
static_assert(EV_EXPLOSION_SMALL == 7);
static_assert(EV_BULLDOZER == 8);
static_assert(EV_BUBBLE == 9);
static_assert(EV_BREAKDOWN_SMOKE_AIRCRAFT == 10);
static_assert(EV_COPPER_MINE_SMOKE == 11);
static_assert(EV_END == 12);
static_assert(VESM_NONE == 0);
static_assert(VESM_STEAM == 1);
static_assert(VESM_DIESEL == 2);
static_assert(VESM_ELECTRIC == 3);
static_assert(VESM_END == 4);
static_assert(to_underlying(VehicleCallbackMask::VisualEffect) == 0);
static_assert(VE_OFFSET_COUNT == 4 && VE_TYPE_COUNT == 2);
static_assert(CalendarTime::MAX_DATE.base() == 1826212865 && CalendarTime::DAYS_IN_YEAR == 365);
static_assert(RAILTYPE_END == 64 && ROADTYPE_END == 63);
static_assert(NUM_AIRPORTS_PER_GRF == 128 && NUM_AIRPORTTILES_PER_GRF == 255);
static_assert(GSF_AIRPORTS == 0x0D && GSF_TRAMTYPES == 0x13);
static_assert(MAX_CATCHMENT == 10 && CalendarTime::MAX_YEAR.base() == 5000000);

static_assert(PR_BUILD_INDUSTRY == 48 && PR_CLEAR_INDUSTRY == 49 && PR_BUILD_INDUSTRY_RAW == 58);

static const OpenTTDDebugServices _rust_debug_services{
	.console = &_debug_console_level,
	.desync = &_debug_desync_level,
	.driver = &_debug_driver_level,
	.fontcache = &_debug_fontcache_level,
	.gamelog = &_debug_gamelog_level,
	.grf = &_debug_grf_level,
	.grf_msg = [](int severity, const char *message, size_t size) noexcept { GrfMsgI(severity, std::string(message, size)); },
	.map = &_debug_map_level,
	.misc = &_debug_misc_level,
	.net = &_debug_net_level,
	.oldloader = &_debug_oldloader_level,
	.print = [](const char *category, size_t category_size, int level, const char *message, size_t size) noexcept { DebugPrint({category, category_size}, level, std::string(message, size)); },
	.script = &_debug_script_level,
	.sl = &_debug_sl_level,
	.sprite = &_debug_sprite_level,
	.yapf = &_debug_yapf_level,
};
/* Bound before main, so Rust Debug and GrfMsg see the native levels from the first message. */
[[maybe_unused]] static const bool _rust_debug_bound = (openttd_rust_debug_bind(&_rust_debug_services), true);
#include "abi-visit-OpenTTDDebugServices.hpp"

/** An EncodedString that Rust encoded with GetEncodedStringWithArgs's encoding. */
EncodedString RustEncodedString(std::string_view bytes)
{
	return EncodedString{std::string{bytes}};
}

/** The NewsReference alternative a Rust record names; no C++ variant layout crosses. */
static NewsReference RustNewsReference(const OpenTTDNewsReference &reference) noexcept
{
	switch (reference.index) {
		case 0: return {};
		case 1: return TileIndex{reference.value};
		case 2: return VehicleID{reference.value};
		case 3: return StationID{static_cast<uint16_t>(reference.value)};
		case 4: return IndustryID{static_cast<uint16_t>(reference.value)};
		case 5: return TownID{static_cast<uint16_t>(reference.value)};
		case 6: return EngineID{static_cast<uint16_t>(reference.value)};
		default: NOT_REACHED();
	}
}

static_assert(sizeof(StringParameter) <= sizeof(OpenTTDStringParameterSlot) && alignof(StringParameter) <= alignof(OpenTTDStringParameterSlot));
/** The string parameter a Rust descriptor borrows. */
static StringParameter RustStringParameter(const OpenTTDRustEncodedParameter &parameter) noexcept
{
	switch (parameter.kind) {
		case 0: return std::monostate{};
		case 1: return parameter.value;
		case 2: return std::string_view{reinterpret_cast<const char *>(parameter.bytes), parameter.length};
		default: NOT_REACHED();
	}
}

static void RustSinkString(OpenTTDRustStringSink sink, void *target, std::string_view string) noexcept
{
	sink(target, reinterpret_cast<const uint8_t *>(string.data()), string.size());
}

static_assert(WL_INFO == 0 && WL_WARNING == 1 && WL_ERROR == 2 && WL_CRITICAL == 3);
static_assert(std::is_same_v<std::underlying_type_t<TextColour>, uint16_t> && TC_SILVER == 0x01 && TC_LIGHT_BLUE == 0x0D);
static_assert(CC_DEFAULT == TC_SILVER && CC_WARNING == TC_LIGHT_BLUE);
static_assert(std::is_same_v<std::underlying_type_t<NetworkAction>, uint8_t> && NETWORK_ACTION_JOIN == 0 && NETWORK_ACTION_LEAVE == 1 && NETWORK_ACTION_SERVER_MESSAGE == 2 && NETWORK_ACTION_COMPANY_NEW == 10 && NETWORK_ACTION_KICKED == 11);
static_assert(std::is_same_v<std::underlying_type_t<DestType>, uint8_t> && DESTTYPE_BROADCAST == 0 && DESTTYPE_CLIENT == 2);
static const OpenTTDNewsServices _rust_news_services{
	.add_news_item = [](const OpenTTDAddNewsItemArgs *args) noexcept {
		AddNewsItem(RustEncodedString({reinterpret_cast<const char *>(args->headline), args->headline_length}), static_cast<NewsType>(args->type), static_cast<NewsStyle>(args->style),
			NewsFlags(args->flags), RustNewsReference(args->ref1), RustNewsReference(args->ref2), std::unique_ptr<NewsAllocatedData>(args->data), static_cast<AdviceType>(args->advice_type));
	},
	.assert_encoded = [](uint32_t codepoint, size_t length) noexcept {
		AssertRustEncoded({.bytes = nullptr, .length = 0, .diagnostic_count = 0, .assertion_offset = 0, .assertion_length = length, .assertion_codepoint = codepoint, .apply = 0, .assertion_kind = 2}, {});
	},
	.company_news_company_name = [](const NewsAllocatedData *data, OpenTTDRustStringSink sink, void *target) noexcept { RustSinkString(sink, target, static_cast<const CompanyNewsInformation *>(data)->company_name); },
	.company_news_information = [](uint32_t title, const Company *c, const Company *other) noexcept -> NewsAllocatedData * { return new CompanyNewsInformation(StringID{title}, c, other); },
	.company_news_other_company_name = [](const NewsAllocatedData *data, OpenTTDRustStringSink sink, void *target) noexcept { RustSinkString(sink, target, static_cast<const CompanyNewsInformation *>(data)->other_company_name); },
	.delete_industry_news = [](uint16_t industry) noexcept { DeleteIndustryNews(IndustryID{industry}); },
	.delete_station_news = [](uint16_t station) noexcept { DeleteStationNews(StationID{station}); },
	.delete_vehicle_news = [](uint32_t vehicle, uint8_t advice_type) noexcept { DeleteVehicleNews(VehicleID{vehicle}, static_cast<AdviceType>(advice_type)); },
	.get_string = [](uint32_t string, const OpenTTDRustEncodedParameter *args, OpenTTDStringParameterSlot *slots, size_t count, OpenTTDRustStringSink sink, void *target) noexcept {
		/* The parameter array lives in the caller's stack slots, as MakeParameters builds its array. */
		std::span<StringParameter> params = count == 0 ? std::span<StringParameter>{} : std::span{new (slots) StringParameter[count], count};
		for (size_t i = 0; i < count; ++i) params[i] = RustStringParameter(args[i]);
		RustSinkString(sink, target, GetStringWithArgs(StringID{string}, params));
		std::destroy_n(params.data(), count);
	},
	.iconsole_print = [](uint16_t colour_code, OpenTTDByteSpan string) noexcept {
		IConsolePrint(static_cast<TextColour>(colour_code), std::string_view{reinterpret_cast<const char *>(string.data), string.size});
	},
	.network_server_send_chat = [](uint8_t action, uint8_t type, int32_t dest, OpenTTDByteSpan msg, uint32_t from_id, int64_t data, bool from_admin) noexcept {
		NetworkServerSendChat(static_cast<NetworkAction>(action), static_cast<DestType>(type), dest, {reinterpret_cast<const char *>(msg.data), msg.size}, static_cast<ClientID>(from_id), data, from_admin);
	},
	.network_text_message = [](uint8_t action, uint16_t colour, bool self_send, OpenTTDByteSpan name, OpenTTDByteSpan str, const OpenTTDRustEncodedParameter *data) noexcept {
		NetworkTextMessage(static_cast<NetworkAction>(action), static_cast<TextColour>(colour), self_send, {reinterpret_cast<const char *>(name.data), name.size},
			{reinterpret_cast<const char *>(str.data), str.size}, RustStringParameter(*data));
	},
	.show_error_message = [](OpenTTDByteSpan summary_msg, OpenTTDByteSpan detailed_msg, uint8_t wl, int32_t x, int32_t y, OpenTTDByteSpan extra_msg, uint8_t company) noexcept {
		ShowErrorMessage(RustEncodedString(summary_msg), RustEncodedString(detailed_msg), static_cast<WarningLevel>(wl), x, y, RustEncodedString(extra_msg), CompanyID{company});
	},
	.string_assertions = RUST_ENCODED_STRING_ASSERTIONS,
};
[[maybe_unused]] static const bool _rust_news_bound = (openttd_rust_news_bind(&_rust_news_services), true);
#include "abi-visit-OpenTTDNewsServices.hpp"

static_assert(ScriptEvent::ET_SUBSIDY_OFFER == 2 && ScriptEvent::ET_SUBSIDY_OFFER_EXPIRED == 3 && ScriptEvent::ET_SUBSIDY_AWARDED == 4 && ScriptEvent::ET_SUBSIDY_EXPIRED == 5);
static_assert(ScriptEvent::ET_ENGINE_PREVIEW == 6 && ScriptEvent::ET_ENGINE_AVAILABLE == 18);
static_assert(ScriptEvent::ET_VEHICLE_CRASHED == 12 && ScriptEvent::ET_VEHICLE_WAITING_IN_DEPOT == 14 && ScriptEvent::ET_INDUSTRY_OPEN == 16 && ScriptEvent::ET_INDUSTRY_CLOSE == 17 && ScriptEvent::ET_STATION_FIRST_VEHICLE == 19);
static_assert(ScriptEvent::ET_DISASTER_ZEPPELINER_CRASHED == 20 && ScriptEvent::ET_DISASTER_ZEPPELINER_CLEARED == 21);
static_assert(ScriptEvent::ET_TOWN_FOUNDED == 22 && ScriptEvent::ET_AIRCRAFT_DEST_TOO_FAR == 23 && ScriptEvent::ET_EXCLUSIVE_TRANSPORT_RIGHTS == 27 && ScriptEvent::ET_ROAD_RECONSTRUCTION == 28);
static_assert(ScriptEvent::ET_VEHICLE_AUTOREPLACED == 29);
static_assert(ScriptEvent::ET_GOAL_QUESTION_ANSWER == 26 && ScriptEvent::ET_STORYPAGE_BUTTON_CLICK == 30 && ScriptEvent::ET_STORYPAGE_TILE_SELECT == 31 && ScriptEvent::ET_STORYPAGE_VEHICLE_SELECT == 32);
static_assert(ScriptEvent::ET_COMPANY_RENAMED == 33 && ScriptEvent::ET_PRESIDENT_RENAMED == 34);
static_assert(ScriptEventVehicleCrashed::CRASH_RV_LEVEL_CROSSING == 1 && ScriptEventVehicleCrashed::CRASH_RV_UFO == 2 && ScriptEventVehicleCrashed::CRASH_PLANE_LANDING == 3 && ScriptEventVehicleCrashed::CRASH_AIRCRAFT_NO_AIRPORT == 4);

/** Construct the native event a Rust record names: each case only constructs its class. */
static ScriptEvent *RustScriptEvent(const OpenTTDScriptEvent &e) noexcept
{
	switch (e.type) {
		case ScriptEvent::ET_SUBSIDY_OFFER: return new ScriptEventSubsidyOffer(SubsidyID{e.subsidy});
		case ScriptEvent::ET_SUBSIDY_OFFER_EXPIRED: return new ScriptEventSubsidyOfferExpired(SubsidyID{e.subsidy});
		case ScriptEvent::ET_SUBSIDY_AWARDED: return new ScriptEventSubsidyAwarded(SubsidyID{e.subsidy});
		case ScriptEvent::ET_SUBSIDY_EXPIRED: return new ScriptEventSubsidyExpired(SubsidyID{e.subsidy});
		case ScriptEvent::ET_ENGINE_PREVIEW: return new ScriptEventEnginePreview(EngineID{e.engine});
		case ScriptEvent::ET_COMPANY_NEW: return new ScriptEventCompanyNew(CompanyID{e.company});
		case ScriptEvent::ET_COMPANY_IN_TROUBLE: return new ScriptEventCompanyInTrouble(CompanyID{e.company});
		case ScriptEvent::ET_COMPANY_ASK_MERGER: return new ScriptEventCompanyAskMerger(CompanyID{e.company}, Money{e.value});
		case ScriptEvent::ET_COMPANY_MERGER: return new ScriptEventCompanyMerger(CompanyID{e.company}, CompanyID{e.other_company});
		case ScriptEvent::ET_COMPANY_BANKRUPT: return new ScriptEventCompanyBankrupt(CompanyID{e.company});
		case ScriptEvent::ET_VEHICLE_CRASHED: return new ScriptEventVehicleCrashed(VehicleID{e.vehicle}, TileIndex{e.tile}, static_cast<ScriptEventVehicleCrashed::CrashReason>(e.crash_reason), e.victims, CompanyID{e.company});
		case ScriptEvent::ET_VEHICLE_WAITING_IN_DEPOT: return new ScriptEventVehicleWaitingInDepot(VehicleID{e.vehicle});
		case ScriptEvent::ET_INDUSTRY_OPEN: return new ScriptEventIndustryOpen(IndustryID{e.industry});
		case ScriptEvent::ET_INDUSTRY_CLOSE: return new ScriptEventIndustryClose(IndustryID{e.industry});
		case ScriptEvent::ET_ENGINE_AVAILABLE: return new ScriptEventEngineAvailable(EngineID{e.engine});
		case ScriptEvent::ET_STATION_FIRST_VEHICLE: return new ScriptEventStationFirstVehicle(StationID{e.station}, VehicleID{e.vehicle});
		case ScriptEvent::ET_DISASTER_ZEPPELINER_CRASHED: return new ScriptEventDisasterZeppelinerCrashed(StationID{e.station});
		case ScriptEvent::ET_DISASTER_ZEPPELINER_CLEARED: return new ScriptEventDisasterZeppelinerCleared(StationID{e.station});
		case ScriptEvent::ET_TOWN_FOUNDED: return new ScriptEventTownFounded(TownID{e.town});
		case ScriptEvent::ET_AIRCRAFT_DEST_TOO_FAR: return new ScriptEventAircraftDestTooFar(VehicleID{e.vehicle});
		case ScriptEvent::ET_GOAL_QUESTION_ANSWER: return new ScriptEventGoalQuestionAnswer(e.unique_id, CompanyID{e.company}, static_cast<ScriptGoal::QuestionButton>(e.button));
		case ScriptEvent::ET_EXCLUSIVE_TRANSPORT_RIGHTS: return new ScriptEventExclusiveTransportRights(CompanyID{e.company}, TownID{e.town});
		case ScriptEvent::ET_ROAD_RECONSTRUCTION: return new ScriptEventRoadReconstruction(CompanyID{e.company}, TownID{e.town});
		case ScriptEvent::ET_VEHICLE_AUTOREPLACED: return new ScriptEventVehicleAutoReplaced(VehicleID{e.vehicle}, VehicleID{e.other_vehicle});
		case ScriptEvent::ET_STORYPAGE_BUTTON_CLICK: return new ScriptEventStoryPageButtonClick(CompanyID{e.company}, StoryPageID{e.page}, StoryPageElementID{e.element});
		case ScriptEvent::ET_STORYPAGE_TILE_SELECT: return new ScriptEventStoryPageTileSelect(CompanyID{e.company}, StoryPageID{e.page}, StoryPageElementID{e.element}, TileIndex{e.tile});
		case ScriptEvent::ET_STORYPAGE_VEHICLE_SELECT: return new ScriptEventStoryPageVehicleSelect(CompanyID{e.company}, StoryPageID{e.page}, StoryPageElementID{e.element}, VehicleID{e.vehicle});
		case ScriptEvent::ET_COMPANY_RENAMED: return new ScriptEventCompanyRenamed(CompanyID{e.company}, std::string(reinterpret_cast<const char *>(e.text), e.text_length));
		case ScriptEvent::ET_PRESIDENT_RENAMED: return new ScriptEventPresidentRenamed(CompanyID{e.company}, std::string(reinterpret_cast<const char *>(e.text), e.text_length));
		default: NOT_REACHED();
	}
}

static const OpenTTDScriptEventServices _rust_script_event_services{
	.ai_broadcast = [](const OpenTTDScriptEvent *event, uint8_t skip_company) noexcept { AI::BroadcastNewEvent(RustScriptEvent(*event), CompanyID{skip_company}); },
	.ai_new = [](uint8_t company, const OpenTTDScriptEvent *event) noexcept { AI::NewEvent(CompanyID{company}, RustScriptEvent(*event)); },
	.game_new = [](const OpenTTDScriptEvent *event) noexcept { Game::NewEvent(RustScriptEvent(*event)); },
};
[[maybe_unused]] static const bool _rust_script_event_bound = (openttd_rust_script_event_bind(&_rust_script_event_services), true);
#include "abi-visit-OpenTTDScriptEventServices.hpp"

static_assert(WC_GOAL_QUESTION == 13 && WC_TOWN_AUTHORITY == 22 && WC_VEHICLE_DETAILS == 23 && WC_VEHICLE_REFIT == 24 && WC_VEHICLE_ORDERS == 25 && WC_VEHICLE_TIMETABLE == 27);
static_assert(WC_COMPANY_COLOUR == 28 && WC_SELECT_STATION == 30 && WC_TOWN_DIRECTORY == 32 && WC_SIGN_LIST == 36 && WC_GOALS_LIST == 38 && WC_STORY_BOOK == 39);
static_assert(WC_STATION_LIST == 40 && WC_TRAINS_LIST == 41 && WC_ROADVEH_LIST == 42 && WC_SHIPS_LIST == 43 && WC_AIRCRAFT_LIST == 44 && WC_TOWN_VIEW == 45);
static_assert(WC_VEHICLE_VIEW == 46 && WC_STATION_VIEW == 47 && WC_VEHICLE_DEPOT == 48 && WC_INDUSTRY_VIEW == 50 && WC_COMPANY == 51 && WC_BUILD_VEHICLE == 54);
static_assert(WC_BUILD_TOOLBAR == 3 && WC_REPLACE_VEHICLE == 26);
static_assert(WC_MAIN_TOOLBAR == 1 && WC_BUILD_INDUSTRY == 62 && WC_CLIENT_LIST == 68 && WC_NETWORK_STATUS_WINDOW == 69 && WC_SEND_NETWORK_MSG == 72 && WC_COMPANY_LEAGUE == 81);
static_assert(WC_INDUSTRY_PRODUCTION == 84 && WC_TOWN_CARGO_GRAPH == 85 && WC_ENGINE_PREVIEW == 88 && WC_GAME_OPTIONS == 91 && WN_NETWORK_STATUS_WINDOW_JOIN == 0);
static_assert(WC_SMALLMAP == 8 && WC_INCOME_GRAPH == 76 && WC_OPERATING_PROFIT == 77 && WC_DELIVERED_CARGO == 78 && WC_PERFORMANCE_HISTORY == 79 && WC_COMPANY_VALUE == 80 && WC_LINKGRAPH_LEGEND == 102);
static_assert(std::is_same_v<WidgetID, int32_t> && std::is_same_v<std::underlying_type_t<WindowClass>, uint16_t> && std::is_same_v<std::underlying_type_t<WindowNumberEnum>, uint8_t>);
static_assert(TDIWD_POPULATION_CHANGE == 1 && TDIWD_FORCE_RESORT == 2);
static_assert(VIWD_CONSIST_CHANGED == -3);
static_assert(WID_SV_CLOSE_AIRPORT == 11);
static_assert(WID_VV_START_STOP == 2 && WID_VV_REFIT == 7);

static const OpenTTDWindowServices _rust_window_services{
	.close_window_by_class = [](uint16_t cls, int32_t data) noexcept { CloseWindowByClass(static_cast<WindowClass>(cls), data); },
	.close_window_by_id = [](uint16_t cls, int32_t number, bool force, int32_t data) noexcept { CloseWindowById(static_cast<WindowClass>(cls), number, force, data); },
	.delete_newgrf_inspect_window = [](uint8_t feature, uint32_t index) noexcept { DeleteNewGRFInspectWindow(static_cast<GrfSpecFeature>(feature), index); },
	.invalidate_newgrf_inspect_window = [](uint8_t feature, uint32_t index) noexcept { InvalidateNewGRFInspectWindow(static_cast<GrfSpecFeature>(feature), index); },
	.invalidate_window_classes_data = [](uint16_t cls, int32_t data, bool gui_scope) noexcept { InvalidateWindowClassesData(static_cast<WindowClass>(cls), data, gui_scope); },
	.invalidate_window_data = [](uint16_t cls, int32_t number, int32_t data, bool gui_scope) noexcept { InvalidateWindowData(static_cast<WindowClass>(cls), number, data, gui_scope); },
	.set_window_classes_dirty = [](uint16_t cls) noexcept { SetWindowClassesDirty(static_cast<WindowClass>(cls)); },
	.set_window_dirty = [](uint16_t cls, int32_t number) noexcept { SetWindowDirty(static_cast<WindowClass>(cls), number); },
	.set_window_widget_dirty = [](uint16_t cls, int32_t number, int32_t widget_index) noexcept { SetWindowWidgetDirty(static_cast<WindowClass>(cls), number, widget_index); },
};
[[maybe_unused]] static const bool _rust_window_bound = (openttd_rust_window_bind(&_rust_window_services), true);
#include "abi-visit-OpenTTDWindowServices.hpp"
static_assert(PFE_GAMELOOP == 0 && PFE_GL_ECONOMY == 1 && PFE_GL_TRAINS == 2 && PFE_GL_ROADVEHS == 3 && PFE_GL_SHIPS == 4 && PFE_GL_AIRCRAFT == 5 && PFE_GL_LANDSCAPE == 6 && PFE_GL_LINKGRAPH == 7 && PFE_ALLSCRIPTS == 12);
static_assert(sizeof(PerformanceMeasurer) == sizeof(OpenTTDPerformanceMeasurer) && alignof(PerformanceMeasurer) == alignof(OpenTTDPerformanceMeasurer));
static_assert(sizeof(PerformanceAccumulator) == sizeof(OpenTTDPerformanceAccumulator) && alignof(PerformanceAccumulator) == alignof(OpenTTDPerformanceAccumulator));

static const OpenTTDFramerateServices _rust_framerate_services{
	.accumulator_begin = [](OpenTTDPerformanceAccumulator *storage, uint8_t elem) noexcept { new (storage) PerformanceAccumulator(static_cast<PerformanceElement>(elem)); },
	.accumulator_end = [](OpenTTDPerformanceAccumulator *storage) noexcept { reinterpret_cast<PerformanceAccumulator *>(storage)->~PerformanceAccumulator(); },
	.accumulator_reset = [](uint8_t elem) noexcept { PerformanceAccumulator::Reset(static_cast<PerformanceElement>(elem)); },
	.measurer_begin = [](OpenTTDPerformanceMeasurer *storage, uint8_t elem) noexcept { new (storage) PerformanceMeasurer(static_cast<PerformanceElement>(elem)); },
	.measurer_end = [](OpenTTDPerformanceMeasurer *storage) noexcept { reinterpret_cast<PerformanceMeasurer *>(storage)->~PerformanceMeasurer(); },
	.measurer_paused = [](uint8_t elem) noexcept { PerformanceMeasurer::Paused(static_cast<PerformanceElement>(elem)); },
	.measurer_set_inactive = [](uint8_t elem) noexcept { PerformanceMeasurer::SetInactive(static_cast<PerformanceElement>(elem)); },
};
const OpenTTDFramerateServices &GetRustFramerateServices() noexcept { return _rust_framerate_services; }
[[maybe_unused]] static const bool _rust_framerate_bound = (openttd_rust_framerate_bind(&_rust_framerate_services), true);
#include "abi-visit-OpenTTDFramerateServices.hpp"
/** The tables bound once for the process. */
bool CheckAbi_debug() { return AbiServicesComplete(_rust_debug_services) && AbiServicesComplete(_rust_framerate_services) && AbiServicesComplete(_rust_news_services) && AbiServicesComplete(_rust_script_event_services) && AbiServicesComplete(_rust_window_services); }
