/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file network_command.cpp Command handling over network connections. */

#include "../stdafx.h"
#include "network_base.h"
#include "network_internal.h"
#include "../command_func.h"
#include "../company_func.h"
#include "../settings_type.h"
#include "../airport_cmd.h"
#include "../autoreplace_cmd.h"
#include "../company_cmd.h"
#include "../depot_cmd.h"
#include "../dock_cmd.h"
#include "../economy_cmd.h"
#include "../engine_cmd.h"
#include "../error_func.h"
#include "../goal_cmd.h"
#include "../group_cmd.h"
#include "../industry_cmd.h"
#include "../landscape_cmd.h"
#include "../league_cmd.h"
#include "../misc_cmd.h"
#include "../news_cmd.h"
#include "../object_cmd.h"
#include "../order_cmd.h"
#include "../rail_cmd.h"
#include "../road_cmd.h"
#include "../roadveh_cmd.h"
#include "../settings_cmd.h"
#include "../signs_cmd.h"
#include "../station_cmd.h"
#include "../story_cmd.h"
#include "../subsidy_cmd.h"
#include "../terraform_cmd.h"
#include "../timetable_cmd.h"
#include "../town_cmd.h"
#include "../train_cmd.h"
#include "../tree_cmd.h"
#include "../tunnelbridge_cmd.h"
#include "../vehicle_cmd.h"
#include "../viewport_cmd.h"
#include "../water_cmd.h"
#include "../waypoint_cmd.h"
#include "../script/script_cmd.h"
#include "../rust/company_adapter.h"
#include "../rust/command_services.h"
#include "../rust/network_command_table.h"
#include "../console_func.h"

#include "../safeguards.h"

/* Only names for #GetNetworkCallbackIndex: the callbacks are `cc_build_wagon` in `train_gui.rs`, and those of the same names in `rail_gui.rs` and `road_gui.rs`. */
void CcBuildWagon(Commands, const CommandCost &, VehicleID, uint, uint16_t, CargoArray, TileIndex, EngineID, bool, CargoType, ClientID) { NOT_REACHED(); }
void CcBuildRoadTunnel(Commands, const CommandCost &, TileIndex) { NOT_REACHED(); }
void CcBuildRailTunnel(Commands, const CommandCost &, TileIndex) { NOT_REACHED(); }
void CcRoadDepot(Commands, const CommandCost &, TileIndex, RoadType, DiagDirection) { NOT_REACHED(); }
void CcRailDepot(Commands, const CommandCost &, TileIndex, RailType, DiagDirection) { NOT_REACHED(); }
void CcPlaySound_CONSTRUCTION_OTHER(Commands, const CommandCost &, TileIndex) { NOT_REACHED(); }
void CcPlaySound_CONSTRUCTION_RAIL(Commands, const CommandCost &, TileIndex) { NOT_REACHED(); }
void CcStation(Commands, const CommandCost &, TileIndex) { NOT_REACHED(); }
void CcRoadStop(Commands, const CommandCost &, TileIndex, uint8_t, uint8_t, RoadStopType, bool, DiagDirection, RoadType, RoadStopClassID, uint16_t, StationID, bool) { NOT_REACHED(); }
/** As above: both in `group_gui.rs`. */
void CcCreateGroup(Commands, const CommandCost &, GroupID, VehicleType, GroupID) { NOT_REACHED(); }
void CcAddVehicleNewGroup(Commands, const CommandCost &, GroupID, GroupID, VehicleID, bool, const VehicleListIdentifier &) { NOT_REACHED(); }
/** As above: `cc_build_airport` in `airport_gui.rs`. */
void CcBuildAirport(Commands, const CommandCost &, TileIndex) { NOT_REACHED(); }
/** As above: `cc_build_bridge` in `bridge_gui.rs`. */
void CcBuildBridge(Commands, const CommandCost &, TileIndex, TileIndex, TransportType, BridgeType, uint8_t) { NOT_REACHED(); }
/** As above: `cc_build_docks` in `dock_gui.rs`. */
void CcBuildDocks(Commands, const CommandCost &, TileIndex) { NOT_REACHED(); }
/** As above: `cc_play_sound_construction_water` in `dock_gui.rs`. */
void CcPlaySound_CONSTRUCTION_WATER(Commands, const CommandCost &, TileIndex) { NOT_REACHED(); }
/** As above: `cc_play_sound_explosion` in `main_gui.rs`. */
void CcPlaySound_EXPLOSION(Commands, const CommandCost &, TileIndex) { NOT_REACHED(); }
/** As above: `cc_move_station_name` in `station_cmd.rs`. */
void CcMoveStationName(Commands, const CommandCost &, StationID) { NOT_REACHED(); }
/** As above: `cc_move_waypoint_name` in `station_cmd/waypoint.rs`. */
void CcMoveWaypointName(Commands, const CommandCost &, StationID) { NOT_REACHED(); }
/** As above: `cc_terraform` in `terraform_gui.rs`. */
void CcTerraform(Commands, const CommandCost &, Money, TileIndex) { NOT_REACHED(); }
/** As above: both in `town_gui.rs`. */
void CcFoundTown(Commands, const CommandCost &, TileIndex) { NOT_REACHED(); }
void CcFoundRandomTown(Commands, const CommandCost &, Money, TownID) { NOT_REACHED(); }

/** As above: both in `vehicle_gui.rs`. */
void CcBuildPrimaryVehicle(Commands, const CommandCost &, VehicleID, uint, uint16_t, CargoArray) { NOT_REACHED(); }
void CcStartStopVehicle(Commands, const CommandCost &, VehicleID, bool) { NOT_REACHED(); }
/** As above: `cc_clone_vehicle` in `depot_gui.rs`. */
void CcCloneVehicle(Commands, const CommandCost &, VehicleID) { NOT_REACHED(); }

/** Typed list of all possible callbacks. */
static constexpr auto _callback_tuple = std::make_tuple(
	(CommandCallback *)nullptr, // Make sure this is actually a pointer-to-function.
	&CcBuildPrimaryVehicle,
	&CcBuildAirport,
	&CcBuildBridge,
	&CcPlaySound_CONSTRUCTION_WATER,
	&CcBuildDocks,
	&CcFoundTown,
	&CcBuildRoadTunnel,
	&CcBuildRailTunnel,
	&CcBuildWagon,
	&CcRoadDepot,
	&CcRailDepot,
	&CcPlaceSign,
	&CcPlaySound_EXPLOSION,
	&CcPlaySound_CONSTRUCTION_OTHER,
	&CcPlaySound_CONSTRUCTION_RAIL,
	&CcStation,
	&CcTerraform,
	&CcAI,
	&CcCloneVehicle,
	&CcCreateGroup,
	&CcFoundRandomTown,
	&CcRoadStop,
	&CcStartStopVehicle,
	&CcGame,
	&CcAddVehicleNewGroup,
	&CcMoveStationName,
	&CcMoveWaypointName
);

#ifdef SILENCE_GCC_FUNCTION_POINTER_CAST
/*
 * We cast specialized function pointers to a generic one, but don't use the
 * converted value to call the function, which is safe, except that GCC
 * helpfully thinks it is not.
 *
 * "Any pointer to function can be converted to a pointer to a different function type.
 * Calling the function through a pointer to a different function type is undefined,
 * but converting such pointer back to pointer to the original function type yields
 * the pointer to the original function." */
#	pragma GCC diagnostic push
#	pragma GCC diagnostic ignored "-Wcast-function-type"
#endif

/* Helpers to generate the callback table from the callback list. */

inline constexpr size_t _callback_tuple_size = std::tuple_size_v<decltype(_callback_tuple)>;

template <size_t... i>
inline auto MakeCallbackTable(std::index_sequence<i...>) noexcept
{
	return std::array<CommandCallback *, sizeof...(i)>{{ reinterpret_cast<CommandCallback *>(reinterpret_cast<void(*)()>(std::get<i>(_callback_tuple)))... }}; // MingW64 fails linking when casting a pointer to its own type. To work around, cast it to some other type first.
}

/** Type-erased table of callbacks. */
static const auto _callback_table = MakeCallbackTable(std::make_index_sequence<_callback_tuple_size>{});

/**
 * The index of a callback in the callback table, which goes over the network.
 * @param callback The callback, which must be registered here to be used when Posting commands.
 * @return The index.
 */
uint8_t GetNetworkCallbackIndex(CommandCallback *callback)
{
	auto it = std::ranges::find(_callback_table, callback);
	assert(it != _callback_table.end());
	return it == _callback_table.end() ? 0 : static_cast<uint8_t>(it - _callback_table.begin());
}

template <typename T> struct CallbackArgsHelper;
template <typename... Targs>
struct CallbackArgsHelper<void(*const)(Commands, const CommandCost &, Targs...)> {
	using Args = std::tuple<std::decay_t<Targs>...>;
};

/**
 * Call a callback with what Rust hands it.
 * @tparam Tcb Index into the callback list.
 * @param cmd The command that was executed.
 * @param result The result of the executed command.
 * @param tile The tile of the command action.
 * @param args The packed arguments of the command, or the packed values of the callback's own parameters.
 * @param results The packed results of the command.
 */
template <size_t Tcb>
static void CallNetworkCallback(Commands cmd, const CommandCost &result, [[maybe_unused]] TileIndex tile, [[maybe_unused]] std::span<const uint8_t> args, [[maybe_unused]] std::span<const uint8_t> results)
{
	using Tcallback = std::tuple_element_t<Tcb, decltype(_callback_tuple)>;
	constexpr auto callback = std::get<Tcb>(_callback_tuple);
	if constexpr (Tcb == 0) {
		NOT_REACHED();
	} else if constexpr (std::is_same_v<Tcallback, CommandCallback * const>) {
		/* Callback that doesn't need any command arguments. */
		callback(cmd, result, tile);
	} else if constexpr (std::is_same_v<Tcallback, CommandCallbackData * const>) {
		/* Generic callback that takes packed arguments as a buffer. */
		callback(cmd, result, CommandDataBuffer(args.begin(), args.end()), CommandDataBuffer(results.begin(), results.end()));
	} else {
		/* Callback with arguments. */
		std::apply(callback, std::tuple_cat(std::tie(cmd, result), EndianBufferReader::ToValue<typename CallbackArgsHelper<Tcallback>::Args>(args)));
	}
}

using NetworkCallbackProc = void(Commands, const CommandCost &, TileIndex, std::span<const uint8_t>, std::span<const uint8_t>);
template <size_t... i>
static constexpr auto MakeCallbackCalls(std::index_sequence<i...>) noexcept
{
	return std::array<NetworkCallbackProc *, sizeof...(i)>{{ &CallNetworkCallback<i>... }};
}
/** The call of each callback. */
static constexpr auto _callback_calls = MakeCallbackCalls(std::make_index_sequence<_callback_tuple_size>{});
static_assert(_callback_tuple_size == 28); // network_command.rs CALLBACKS

#ifdef SILENCE_GCC_FUNCTION_POINTER_CAST
#	pragma GCC diagnostic pop
#endif

static_assert(CMD_COMPANY_ALLOW_LIST_CTRL == 91);
static_assert(to_underlying(CommandFlag::Offline) == 2);
const OpenTTDNetworkCommandServices &GetRustNetworkCommandServices() noexcept
{
	static const OpenTTDNetworkCommandServices services{
		.company = &GetRustCompanyServices(),
		.native_callback = [](uint8_t index, uint8_t cmd, const CommandCost *result, uint32_t tile, OpenTTDByteSpan args, OpenTTDByteSpan results) noexcept {
			_callback_calls[index](static_cast<Commands>(cmd), *result, TileIndex(tile), {args.data, args.size}, {results.data, results.size});
		},
		.network = []() noexcept { return &GetRustNetworkFrameServices(); },
	};
	return services;
}

/**
 * Prepare a DoCommand to be send over the network
 * @param cmd The command to execute (a CMD_* value)
 * @param err_message Message prefix to show on error
 * @param callback A callback function to call after the command is finished
 * @param company The company that wants to send the command
 * @param cmd_data The command proc arguments.
 */
void NetworkSendCommand(Commands cmd, StringID err_message, CommandCallback *callback, CompanyID company, const CommandDataBuffer &cmd_data)
{
	openttd_rust_network_send_command(cmd, err_message, GetNetworkCallbackIndex(callback), company.base(), {cmd_data.data(), cmd_data.size()});
}

#include "../rust/service_table_check.hpp"
#include "abi-visit-OpenTTDNetworkCommandServices.hpp"
bool CheckAbi_network_command()
{
	return AbiServicesComplete(GetRustNetworkCommandServices());
}
